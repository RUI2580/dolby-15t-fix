//! 三动作双向主动姿势校准（AxisCalibration.java 的 Rust 移植）。
//!
//! 纯逻辑：Welford 协方差累积、Jacobi 特征分解、Kabsch 极分解、三动作状态机、
//! SharedPreferences 字符串编解码。零 Android 依赖、零外部 crate 依赖。
//! 浮点语义逐行对齐 Java：float 运算保持 f32，`(float) Math.xxx(double)` 一律
//! f64 中间计算后 cast；`Math.toRadians/toDegrees` 用 Java 的运算顺序。

use crate::java_math::{java_max_f32, java_to_degrees_f32, java_to_radians_f32};
use crate::quat_math;

pub const ERR_OK: i32 = 0;
pub const ERR_YAW_TOO_SMALL: i32 = 1;
pub const ERR_PITCH_TOO_SMALL: i32 = 2;
pub const ERR_ROLL_TOO_SMALL: i32 = 3;
pub const ERR_YAW_NOISY: i32 = 4;
pub const ERR_PITCH_NOISY: i32 = 5;
pub const ERR_ROLL_NOISY: i32 = 6;
pub const ERR_NOT_ORTHOGONAL: i32 = 7;
pub const ERR_HANDEDNESS: i32 = 8;

pub const TARGET_YAW_DEG: f32 = 26.0;
pub const TARGET_PITCH_DEG: f32 = 20.0;
pub const TARGET_ROLL_DEG: f32 = 16.0;
pub const MIN_YAW_DEG: f32 = 14.0;
pub const MIN_PITCH_DEG: f32 = 12.0;
pub const MIN_ROLL_DEG: f32 = 10.0;

const SAMPLE_MIN_RAD: f32 = java_to_radians_f32(4.5);
const MIN_LINEARITY: f32 = 0.80;
const ORTHO_MIN_DEG: f32 = 60.0;
const ORTHO_MAX_DEG: f32 = 120.0;
const MIN_TRIPLE_PROD: f32 = 0.35;

/// 持久化与对外展示用的校准结果（对应 `AxisCalibration.Result`）。
#[derive(Clone, Debug, PartialEq)]
pub struct CalibrationResult {
    pub error: i32,
    /// 单位四元数 [w, x, y, z]。
    pub q_cal: [f32; 4],
    /// 总佩戴轴偏修正角（度）。
    pub correction_deg: f32,
    /// 三组实测轴夹角中偏离 90° 最远的值（度）。
    pub ortho_deg: f32,
    /// Kabsch 三轴 RMS 拟合残差（度）。
    pub residual_deg: f32,
    /// 第 1 步双向总摆幅（度）。
    pub yaw_span_deg: f32,
    /// 第 2 步双向总摆幅（度）。
    pub pitch_span_deg: f32,
    /// 第 3 步双向总摆幅（度）。
    pub roll_span_deg: f32,
}

impl CalibrationResult {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        error: i32,
        q_cal: [f32; 4],
        correction_deg: f32,
        ortho_deg: f32,
        residual_deg: f32,
        yaw_span_deg: f32,
        pitch_span_deg: f32,
        roll_span_deg: f32,
    ) -> Self {
        Self {
            error,
            q_cal,
            correction_deg,
            ortho_deg,
            residual_deg,
            yaw_span_deg,
            pitch_span_deg,
            roll_span_deg,
        }
    }

    pub fn is_ok(&self) -> bool {
        self.error == ERR_OK
    }

    pub fn fail(
        error: i32,
        ortho_deg: f32,
        yaw_span: f32,
        pitch_span: f32,
        roll_span: f32,
    ) -> Self {
        Self::new(
            error,
            [1.0, 0.0, 0.0, 0.0],
            0.0,
            ortho_deg,
            0.0,
            yaw_span,
            pitch_span,
            roll_span,
        )
    }
}

/// 双向单轴累积器（Welford 在线去中心化 3x3 协方差）。
#[derive(Clone, Debug)]
pub struct AxisAccumulator {
    n: i32,
    mx: f64,
    my: f64,
    mz: f64,
    cxx: f64,
    cxy: f64,
    cxz: f64,
    cyy: f64,
    cyz: f64,
    czz: f64,
    pos_n: i32,
    neg_n: i32,
    pos_sum_x: f64,
    pos_sum_y: f64,
    pos_sum_z: f64,
    neg_sum_x: f64,
    neg_sum_y: f64,
    neg_sum_z: f64,
    pos_peak_rad: f32,
    neg_peak_rad: f32,
    cur_signed_rad: f32,
    has_first_dir: bool,
    first_dir: [f32; 3],
}

impl Default for AxisAccumulator {
    fn default() -> Self {
        Self::new()
    }
}

impl AxisAccumulator {
    pub fn new() -> Self {
        Self {
            n: 0,
            mx: 0.0,
            my: 0.0,
            mz: 0.0,
            cxx: 0.0,
            cxy: 0.0,
            cxz: 0.0,
            cyy: 0.0,
            cyz: 0.0,
            czz: 0.0,
            pos_n: 0,
            neg_n: 0,
            pos_sum_x: 0.0,
            pos_sum_y: 0.0,
            pos_sum_z: 0.0,
            neg_sum_x: 0.0,
            neg_sum_y: 0.0,
            neg_sum_z: 0.0,
            pos_peak_rad: 0.0,
            neg_peak_rad: 0.0,
            cur_signed_rad: 0.0,
            has_first_dir: false,
            first_dir: [0.0; 3],
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// 添加一帧相对本步起点的旋转向量 [vx, vy, vz]（弧度）。
    pub fn add_rot_vec(&mut self, vx: f32, vy: f32, vz: f32, negative_phase: bool) {
        let ang = ((vx * vx + vy * vy + vz * vz) as f64).sqrt() as f32;
        if !negative_phase {
            self.cur_signed_rad = ang;
            if ang > self.pos_peak_rad {
                self.pos_peak_rad = ang;
            }
            if ang >= SAMPLE_MIN_RAD {
                self.pos_sum_x += vx as f64;
                self.pos_sum_y += vy as f64;
                self.pos_sum_z += vz as f64;
                self.pos_n += 1;
            }
        } else {
            let proj = if self.has_first_dir {
                -(vx * self.first_dir[0] + vy * self.first_dir[1] + vz * self.first_dir[2])
            } else {
                0.0f32
            };
            self.cur_signed_rad = java_max_f32(0.0, proj);
            if self.cur_signed_rad > self.neg_peak_rad {
                self.neg_peak_rad = self.cur_signed_rad;
            }
            if self.cur_signed_rad >= SAMPLE_MIN_RAD {
                self.neg_sum_x += vx as f64;
                self.neg_sum_y += vy as f64;
                self.neg_sum_z += vz as f64;
                self.neg_n += 1;
            }
        }

        if ang < SAMPLE_MIN_RAD {
            return;
        }
        // Welford 在线协方差累积（对正反两侧全轨迹去均值）
        self.n += 1;
        let dx = vx as f64 - self.mx;
        let dy = vy as f64 - self.my;
        let dz = vz as f64 - self.mz;
        let inv_n = 1.0 / self.n as f64;
        self.mx += dx * inv_n;
        self.my += dy * inv_n;
        self.mz += dz * inv_n;
        let dx2 = vx as f64 - self.mx;
        let dy2 = vy as f64 - self.my;
        let dz2 = vz as f64 - self.mz;
        self.cxx += dx * dx2;
        self.cxy += dx * dy2;
        self.cxz += dx * dz2;
        self.cyy += dy * dy2;
        self.cyz += dy * dz2;
        self.czz += dz * dz2;
    }

    /// 锁定正半程方向（由正半程平均向量确定）。
    pub fn lock_first_direction(&mut self) -> bool {
        let len = (self.pos_sum_x * self.pos_sum_x
            + self.pos_sum_y * self.pos_sum_y
            + self.pos_sum_z * self.pos_sum_z)
            .sqrt();
        if self.pos_n < 2 || len < 1e-6 {
            return false;
        }
        self.first_dir[0] = (self.pos_sum_x / len) as f32;
        self.first_dir[1] = (self.pos_sum_y / len) as f32;
        self.first_dir[2] = (self.pos_sum_z / len) as f32;
        self.has_first_dir = true;
        true
    }

    pub fn get_sample_count(&self) -> i32 {
        self.n
    }
    pub fn get_pos_count(&self) -> i32 {
        self.pos_n
    }
    pub fn get_neg_count(&self) -> i32 {
        self.neg_n
    }
    pub fn get_pos_peak_deg(&self) -> f32 {
        java_to_degrees_f32(self.pos_peak_rad as f64)
    }
    pub fn get_neg_peak_deg(&self) -> f32 {
        java_to_degrees_f32(self.neg_peak_rad as f64)
    }
    pub fn get_span_deg(&self) -> f32 {
        self.get_pos_peak_deg() + self.get_neg_peak_deg()
    }
    pub fn get_cur_angle_deg(&self) -> f32 {
        java_to_degrees_f32(self.cur_signed_rad as f64)
    }

    /// 提取有向单位主轴（指向正半程方向），返回第一特征值占比 linearity in [0, 1]。
    pub fn fit_axis(&self, out_axis: &mut [f32; 3]) -> f32 {
        if self.n < 4 || self.pos_n < 2 || self.neg_n < 2 {
            *out_axis = [0.0; 3];
            return 0.0;
        }
        let tr = self.cxx + self.cyy + self.czz;
        if tr < 1e-9 {
            *out_axis = [0.0; 3];
            return 0.0;
        }
        let mut eig_vals = [0.0f64; 3];
        let mut eig_vecs = [0.0f64; 9];
        jacobi3x3(
            self.cxx,
            self.cxy,
            self.cxz,
            self.cyy,
            self.cyz,
            self.czz,
            &mut eig_vals,
            &mut eig_vecs,
        );
        let mut best = 0usize;
        if eig_vals[1] > eig_vals[best] {
            best = 1;
        }
        if eig_vals[2] > eig_vals[best] {
            best = 2;
        }
        let mut ax = eig_vecs[best * 3];
        let mut ay = eig_vecs[best * 3 + 1];
        let mut az = eig_vecs[best * 3 + 2];
        let len = (ax * ax + ay * ay + az * az).sqrt();
        if len < 1e-9 {
            *out_axis = [0.0; 3];
            return 0.0;
        }
        ax /= len;
        ay /= len;
        az /= len;

        // 用 (正半程均值 - 反半程均值) 无歧义确定主轴正方向
        let ref_x = (self.pos_sum_x / self.pos_n as f64) - (self.neg_sum_x / self.neg_n as f64);
        let ref_y = (self.pos_sum_y / self.pos_n as f64) - (self.neg_sum_y / self.neg_n as f64);
        let ref_z = (self.pos_sum_z / self.pos_n as f64) - (self.neg_sum_z / self.neg_n as f64);
        if ax * ref_x + ay * ref_y + az * ref_z < 0.0 {
            ax = -ax;
            ay = -ay;
            az = -az;
        }
        out_axis[0] = ax as f32;
        out_axis[1] = ay as f32;
        out_axis[2] = az as f32;
        quat_math::clamp((eig_vals[best] / tr) as f32, 0.0, 1.0)
    }
}

/// 三轴双向 Kabsch 最小二乘求解。
pub fn solve(
    yaw_acc: &AxisAccumulator,
    pitch_acc: &AxisAccumulator,
    roll_acc: &AxisAccumulator,
) -> CalibrationResult {
    let y_span = yaw_acc.get_span_deg();
    let p_span = pitch_acc.get_span_deg();
    let r_span = roll_acc.get_span_deg();

    if yaw_acc.get_pos_peak_deg() < MIN_YAW_DEG
        || yaw_acc.get_neg_peak_deg() < MIN_YAW_DEG
        || yaw_acc.get_pos_count() < 2
        || yaw_acc.get_neg_count() < 2
    {
        return CalibrationResult::fail(ERR_YAW_TOO_SMALL, 0.0, y_span, p_span, r_span);
    }
    if pitch_acc.get_pos_peak_deg() < MIN_PITCH_DEG
        || pitch_acc.get_neg_peak_deg() < MIN_PITCH_DEG
        || pitch_acc.get_pos_count() < 2
        || pitch_acc.get_neg_count() < 2
    {
        return CalibrationResult::fail(ERR_PITCH_TOO_SMALL, 0.0, y_span, p_span, r_span);
    }
    if roll_acc.get_pos_peak_deg() < MIN_ROLL_DEG
        || roll_acc.get_neg_peak_deg() < MIN_ROLL_DEG
        || roll_acc.get_pos_count() < 2
        || roll_acc.get_neg_count() < 2
    {
        return CalibrationResult::fail(ERR_ROLL_TOO_SMALL, 0.0, y_span, p_span, r_span);
    }

    let mut ay = [0.0f32; 3];
    let mut a_neg_x = [0.0f32; 3];
    let mut az = [0.0f32; 3];
    let y_lin = yaw_acc.fit_axis(&mut ay);
    let p_lin = pitch_acc.fit_axis(&mut a_neg_x);
    let r_lin = roll_acc.fit_axis(&mut az);

    if y_lin < MIN_LINEARITY {
        return CalibrationResult::fail(ERR_YAW_NOISY, 0.0, y_span, p_span, r_span);
    }
    if p_lin < MIN_LINEARITY {
        return CalibrationResult::fail(ERR_PITCH_NOISY, 0.0, y_span, p_span, r_span);
    }
    if r_lin < MIN_LINEARITY {
        return CalibrationResult::fail(ERR_ROLL_NOISY, 0.0, y_span, p_span, r_span);
    }

    // 低头绕 -X，取反得右耳轴 +X
    let ax = [-a_neg_x[0], -a_neg_x[1], -a_neg_x[2]];

    let ang_xy = angle_between_unit_deg(&ax, &ay);
    let ang_yz = angle_between_unit_deg(&ay, &az);
    let ang_zx = angle_between_unit_deg(&az, &ax);
    let mut worst_ortho = ang_xy;
    if (ang_yz - 90.0).abs() > (worst_ortho - 90.0).abs() {
        worst_ortho = ang_yz;
    }
    if (ang_zx - 90.0).abs() > (worst_ortho - 90.0).abs() {
        worst_ortho = ang_zx;
    }
    if ang_xy < ORTHO_MIN_DEG
        || ang_xy > ORTHO_MAX_DEG
        || ang_yz < ORTHO_MIN_DEG
        || ang_yz > ORTHO_MAX_DEG
        || ang_zx < ORTHO_MIN_DEG
        || ang_zx > ORTHO_MAX_DEG
    {
        return CalibrationResult::fail(ERR_NOT_ORTHOGONAL, worst_ortho, y_span, p_span, r_span);
    }

    // 右手系三重积检验：(aX x aY) · aZ
    let cx = (ax[1] * ay[2] - ax[2] * ay[1]) as f64;
    let cy = (ax[2] * ay[0] - ax[0] * ay[2]) as f64;
    let cz = (ax[0] * ay[1] - ax[1] * ay[0]) as f64;
    let triple = cx * az[0] as f64 + cy * az[1] as f64 + cz * az[2] as f64;
    if triple < MIN_TRIPLE_PROD as f64 {
        return CalibrationResult::fail(ERR_HANDEDNESS, worst_ortho, y_span, p_span, r_span);
    }

    // Kabsch 极分解 R = B * (B^T B)^(-1/2)
    let wx = p_lin as f64;
    let wy = y_lin as f64;
    let wz = r_lin as f64;
    let b = [
        [wx * ax[0] as f64, wx * ax[1] as f64, wx * ax[2] as f64],
        [wy * ay[0] as f64, wy * ay[1] as f64, wy * ay[2] as f64],
        [wz * az[0] as f64, wz * az[1] as f64, wz * az[2] as f64],
    ];
    let mut g = [0.0f64; 6];
    g[0] = b[0][0] * b[0][0] + b[1][0] * b[1][0] + b[2][0] * b[2][0];
    g[1] = b[0][0] * b[0][1] + b[1][0] * b[1][1] + b[2][0] * b[2][1];
    g[2] = b[0][0] * b[0][2] + b[1][0] * b[1][2] + b[2][0] * b[2][2];
    g[3] = b[0][1] * b[0][1] + b[1][1] * b[1][1] + b[2][1] * b[2][1];
    g[4] = b[0][1] * b[0][2] + b[1][1] * b[1][2] + b[2][1] * b[2][2];
    g[5] = b[0][2] * b[0][2] + b[1][2] * b[1][2] + b[2][2] * b[2][2];

    let mut eig_vals = [0.0f64; 3];
    let mut eig_vecs = [0.0f64; 9];
    jacobi3x3(
        g[0],
        g[1],
        g[2],
        g[3],
        g[4],
        g[5],
        &mut eig_vals,
        &mut eig_vecs,
    );
    if eig_vals[0] <= 1e-6 || eig_vals[1] <= 1e-6 || eig_vals[2] <= 1e-6 {
        return CalibrationResult::fail(ERR_NOT_ORTHOGONAL, worst_ortho, y_span, p_span, r_span);
    }

    // G^(-1/2) = sum_k (1/sqrt(lambda_k)) * v_k * v_k^T
    let mut g_inv_sqrt = [[0.0f64; 3]; 3];
    for k in 0..3 {
        let inv_s = 1.0 / eig_vals[k].sqrt();
        let vx = eig_vecs[k * 3];
        let vy = eig_vecs[k * 3 + 1];
        let vz = eig_vecs[k * 3 + 2];
        g_inv_sqrt[0][0] += inv_s * vx * vx;
        g_inv_sqrt[0][1] += inv_s * vx * vy;
        g_inv_sqrt[0][2] += inv_s * vx * vz;
        g_inv_sqrt[1][0] += inv_s * vy * vx;
        g_inv_sqrt[1][1] += inv_s * vy * vy;
        g_inv_sqrt[1][2] += inv_s * vy * vz;
        g_inv_sqrt[2][0] += inv_s * vz * vx;
        g_inv_sqrt[2][1] += inv_s * vz * vy;
        g_inv_sqrt[2][2] += inv_s * vz * vz;
    }

    // R = B * G^(-1/2)
    let mut r = [0.0f32; 9];
    for row in 0..3 {
        for col in 0..3 {
            r[row * 3 + col] = (b[row][0] * g_inv_sqrt[0][col]
                + b[row][1] * g_inv_sqrt[1][col]
                + b[row][2] * g_inv_sqrt[2][col]) as f32;
        }
    }

    let mut q_cal = [0.0f32; 4];
    quat_math::from_matrix3(&r, &mut q_cal);
    quat_math::to_matrix3(&q_cal, &mut r);
    let ex = (quat_math::clamp(r[0] * ax[0] + r[1] * ax[1] + r[2] * ax[2], -1.0, 1.0) as f64)
        .acos()
        * 180.0
        / std::f64::consts::PI;
    let ey = (quat_math::clamp(r[3] * ay[0] + r[4] * ay[1] + r[5] * ay[2], -1.0, 1.0) as f64)
        .acos()
        * 180.0
        / std::f64::consts::PI;
    let ez = (quat_math::clamp(r[6] * az[0] + r[7] * az[1] + r[8] * az[2], -1.0, 1.0) as f64)
        .acos()
        * 180.0
        / std::f64::consts::PI;
    let residual_deg = ((ex * ex + ey * ey + ez * ez) / 3.0).sqrt() as f32;

    let id = [1.0f32, 0.0, 0.0, 0.0];
    let corr_deg = java_to_degrees_f32(quat_math::angle_between(&id, &q_cal) as f64);
    CalibrationResult::new(
        ERR_OK,
        q_cal,
        corr_deg,
        worst_ortho,
        residual_deg,
        y_span,
        p_span,
        r_span,
    )
}

fn angle_between_unit_deg(u: &[f32; 3], v: &[f32; 3]) -> f32 {
    let dot = quat_math::clamp(u[0] * v[0] + u[1] * v[1] + u[2] * v[2], -1.0, 1.0);
    java_to_degrees_f32((dot as f64).acos())
}

/// 三动作双向交互式校准状态机。
#[derive(Clone, Debug)]
pub struct Session {
    stage: i32,
    stage_start_ms: i64,
    has_base: bool,
    has_prev: bool,
    has_still_ref: bool,
    q_base: [f32; 4],
    q_step_end: [f32; 4],
    q_prev: [f32; 4],
    q_still_ref: [f32; 4],
    q_delta: [f32; 4],
    rot_vec: [f32; 3],
    reached_since_ms: i64,
    still_since_ms: i64,
    yaw_acc: AxisAccumulator,
    pitch_acc: AxisAccumulator,
    roll_acc: AxisAccumulator,
    result: Option<CalibrationResult>,
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

impl Session {
    pub const STAGE_IDLE: i32 = 0;
    pub const STAGE_YAW_POS: i32 = 1;
    pub const STAGE_YAW_NEG: i32 = 2;
    pub const STAGE_RETURN_1: i32 = 3;
    pub const STAGE_PITCH_POS: i32 = 4;
    pub const STAGE_PITCH_NEG: i32 = 5;
    pub const STAGE_RETURN_2: i32 = 6;
    pub const STAGE_ROLL_POS: i32 = 7;
    pub const STAGE_ROLL_NEG: i32 = 8;
    pub const STAGE_DONE: i32 = 9;
    pub const STAGE_ERROR: i32 = 10;

    const SETTLE_MS: i64 = 260;
    const HOLD_SIDE_MS: i64 = 200;
    const RETURN_NEAR_HOLD_MS: i64 = 380;
    const RETURN_STILL_HOLD_MS: i64 = 1000;
    const RETURN_NEAR_RAD: f32 = java_to_radians_f32(11.0);
    const RETURN_AWAY_RAD: f32 = java_to_radians_f32(9.0);
    const STILL_EPS_RAD: f32 = java_to_radians_f32(3.0);
    const JUMP_GUARD_RAD: f32 = java_to_radians_f32(28.0);

    pub fn new() -> Self {
        Self {
            stage: Self::STAGE_IDLE,
            stage_start_ms: 0,
            has_base: false,
            has_prev: false,
            has_still_ref: false,
            q_base: [1.0, 0.0, 0.0, 0.0],
            q_step_end: [1.0, 0.0, 0.0, 0.0],
            q_prev: [1.0, 0.0, 0.0, 0.0],
            q_still_ref: [1.0, 0.0, 0.0, 0.0],
            q_delta: [0.0; 4],
            rot_vec: [0.0; 3],
            reached_since_ms: 0,
            still_since_ms: 0,
            yaw_acc: AxisAccumulator::new(),
            pitch_acc: AxisAccumulator::new(),
            roll_acc: AxisAccumulator::new(),
            result: None,
        }
    }

    pub fn get_stage(&self) -> i32 {
        self.stage
    }
    pub fn result(&self) -> Option<&CalibrationResult> {
        self.result.as_ref()
    }

    pub fn is_running(&self) -> bool {
        self.stage >= Self::STAGE_YAW_POS && self.stage <= Self::STAGE_ROLL_NEG
    }

    pub fn get_step_peak_deg(&self) -> f32 {
        match self.stage {
            Self::STAGE_YAW_POS => self.yaw_acc.get_pos_peak_deg(),
            Self::STAGE_YAW_NEG => self.yaw_acc.get_neg_peak_deg(),
            Self::STAGE_PITCH_POS => self.pitch_acc.get_pos_peak_deg(),
            Self::STAGE_PITCH_NEG => self.pitch_acc.get_neg_peak_deg(),
            Self::STAGE_ROLL_POS => self.roll_acc.get_pos_peak_deg(),
            Self::STAGE_ROLL_NEG => self.roll_acc.get_neg_peak_deg(),
            _ => 0.0,
        }
    }

    pub fn get_step_target_deg(&self) -> f32 {
        match self.stage {
            Self::STAGE_YAW_POS | Self::STAGE_YAW_NEG => TARGET_YAW_DEG,
            Self::STAGE_PITCH_POS | Self::STAGE_PITCH_NEG => TARGET_PITCH_DEG,
            Self::STAGE_ROLL_POS | Self::STAGE_ROLL_NEG => TARGET_ROLL_DEG,
            _ => 0.0,
        }
    }

    pub fn get_step_progress(&self) -> f32 {
        let tgt = self.get_step_target_deg();
        if tgt > 0.0 {
            return quat_math::clamp(self.get_step_peak_deg() / tgt, 0.0, 1.0);
        }
        if self.stage == Self::STAGE_RETURN_1
            || self.stage == Self::STAGE_RETURN_2
            || self.stage == Self::STAGE_DONE
        {
            return 1.0;
        }
        0.0
    }

    pub fn can_advance_manually(&self) -> bool {
        match self.stage {
            Self::STAGE_YAW_POS => {
                self.yaw_acc.get_pos_peak_deg() >= MIN_YAW_DEG && self.yaw_acc.get_pos_count() >= 2
            }
            Self::STAGE_YAW_NEG => {
                self.yaw_acc.get_neg_peak_deg() >= MIN_YAW_DEG && self.yaw_acc.get_neg_count() >= 2
            }
            Self::STAGE_PITCH_POS => {
                self.pitch_acc.get_pos_peak_deg() >= MIN_PITCH_DEG
                    && self.pitch_acc.get_pos_count() >= 2
            }
            Self::STAGE_PITCH_NEG => {
                self.pitch_acc.get_neg_peak_deg() >= MIN_PITCH_DEG
                    && self.pitch_acc.get_neg_count() >= 2
            }
            Self::STAGE_ROLL_POS => {
                self.roll_acc.get_pos_peak_deg() >= MIN_ROLL_DEG
                    && self.roll_acc.get_pos_count() >= 2
            }
            Self::STAGE_ROLL_NEG => {
                self.roll_acc.get_neg_peak_deg() >= MIN_ROLL_DEG
                    && self.roll_acc.get_neg_count() >= 2
            }
            Self::STAGE_RETURN_1 | Self::STAGE_RETURN_2 => true,
            _ => false,
        }
    }

    pub fn start(&mut self, now_ms: i64) {
        self.yaw_acc.reset();
        self.pitch_acc.reset();
        self.roll_acc.reset();
        self.result = None;
        self.enter_stage(Self::STAGE_YAW_POS, now_ms, true);
    }

    pub fn cancel(&mut self) {
        self.stage = Self::STAGE_IDLE;
        self.has_base = false;
        self.has_prev = false;
        self.has_still_ref = false;
    }

    pub fn advance_manually(&mut self, now_ms: i64) -> bool {
        if !self.can_advance_manually() {
            return false;
        }
        match self.stage {
            Self::STAGE_YAW_POS => {
                if !self.yaw_acc.lock_first_direction() {
                    return false;
                }
                self.enter_stage(Self::STAGE_YAW_NEG, now_ms, false);
                true
            }
            Self::STAGE_YAW_NEG => {
                self.q_step_end = self.q_prev;
                self.enter_stage(Self::STAGE_RETURN_1, now_ms, false);
                true
            }
            Self::STAGE_RETURN_1 => {
                self.enter_stage(Self::STAGE_PITCH_POS, now_ms, true);
                true
            }
            Self::STAGE_PITCH_POS => {
                if !self.pitch_acc.lock_first_direction() {
                    return false;
                }
                self.enter_stage(Self::STAGE_PITCH_NEG, now_ms, false);
                true
            }
            Self::STAGE_PITCH_NEG => {
                self.q_step_end = self.q_prev;
                self.enter_stage(Self::STAGE_RETURN_2, now_ms, false);
                true
            }
            Self::STAGE_RETURN_2 => {
                self.enter_stage(Self::STAGE_ROLL_POS, now_ms, true);
                true
            }
            Self::STAGE_ROLL_POS => {
                if !self.roll_acc.lock_first_direction() {
                    return false;
                }
                self.enter_stage(Self::STAGE_ROLL_NEG, now_ms, false);
                true
            }
            Self::STAGE_ROLL_NEG => {
                self.finish_solve();
                true
            }
            _ => false,
        }
    }

    fn enter_stage(&mut self, next: i32, now_ms: i64, reset_base: bool) {
        self.stage = next;
        self.stage_start_ms = now_ms;
        if reset_base {
            self.has_base = false;
        }
        self.has_prev = false;
        self.has_still_ref = false;
        self.reached_since_ms = 0;
        self.still_since_ms = now_ms;
    }

    /// 喂入一帧未校准的相对姿态四元数 qRawRel。返回 true 表示阶段发生切换。
    pub fn on_sample(&mut self, q_raw_rel: &[f32], now_ms: i64) -> bool {
        if !self.is_running() {
            return false;
        }
        let q = [q_raw_rel[0], q_raw_rel[1], q_raw_rel[2], q_raw_rel[3]];
        if self.has_prev && quat_math::angle_between(&self.q_prev, &q) > Self::JUMP_GUARD_RAD {
            self.q_prev = q;
            return false;
        }
        self.q_prev = q;
        self.has_prev = true;

        if self.stage == Self::STAGE_RETURN_1 || self.stage == Self::STAGE_RETURN_2 {
            let next = if self.stage == Self::STAGE_RETURN_1 {
                Self::STAGE_PITCH_POS
            } else {
                Self::STAGE_ROLL_POS
            };
            return self.handle_return(&q, now_ms, next);
        }

        if self.stage == Self::STAGE_YAW_POS
            && now_ms.wrapping_sub(self.stage_start_ms) < Self::SETTLE_MS
        {
            return false;
        }
        if !self.has_base {
            self.q_base = q;
            self.has_base = true;
            return false;
        }

        quat_math::relative(&self.q_base, &q, &mut self.q_delta);
        quat_math::to_axis_angle_vec(&self.q_delta, &mut self.rot_vec);

        match self.stage {
            Self::STAGE_YAW_POS => {
                self.handle_half_step(0, false, TARGET_YAW_DEG, now_ms, Self::STAGE_YAW_NEG, false)
            }
            Self::STAGE_YAW_NEG => {
                self.handle_half_step(0, true, TARGET_YAW_DEG, now_ms, Self::STAGE_RETURN_1, true)
            }
            Self::STAGE_PITCH_POS => self.handle_half_step(
                1,
                false,
                TARGET_PITCH_DEG,
                now_ms,
                Self::STAGE_PITCH_NEG,
                false,
            ),
            Self::STAGE_PITCH_NEG => self.handle_half_step(
                1,
                true,
                TARGET_PITCH_DEG,
                now_ms,
                Self::STAGE_RETURN_2,
                true,
            ),
            Self::STAGE_ROLL_POS => self.handle_half_step(
                2,
                false,
                TARGET_ROLL_DEG,
                now_ms,
                Self::STAGE_ROLL_NEG,
                false,
            ),
            Self::STAGE_ROLL_NEG => {
                self.handle_half_step(2, true, TARGET_ROLL_DEG, now_ms, Self::STAGE_DONE, true)
            }
            _ => false,
        }
    }

    fn handle_half_step(
        &mut self,
        axis: usize,
        neg_phase: bool,
        target_deg: f32,
        now_ms: i64,
        next_stage: i32,
        end_of_axis: bool,
    ) -> bool {
        let rot = self.rot_vec;
        let peak = {
            let acc = match axis {
                0 => &mut self.yaw_acc,
                1 => &mut self.pitch_acc,
                _ => &mut self.roll_acc,
            };
            acc.add_rot_vec(rot[0], rot[1], rot[2], neg_phase);
            if neg_phase {
                acc.get_neg_peak_deg()
            } else {
                acc.get_pos_peak_deg()
            }
        };
        if peak >= target_deg {
            if self.reached_since_ms == 0 {
                self.reached_since_ms = now_ms;
            }
            if now_ms.wrapping_sub(self.reached_since_ms) >= Self::HOLD_SIDE_MS {
                if !neg_phase {
                    let ok = match axis {
                        0 => self.yaw_acc.lock_first_direction(),
                        1 => self.pitch_acc.lock_first_direction(),
                        _ => self.roll_acc.lock_first_direction(),
                    };
                    if !ok {
                        return false;
                    }
                    self.enter_stage(next_stage, now_ms, false);
                    return true;
                }
                if next_stage == Self::STAGE_DONE {
                    self.finish_solve();
                    return true;
                }
                if end_of_axis {
                    self.q_step_end = self.q_prev;
                }
                self.enter_stage(next_stage, now_ms, false);
                return true;
            }
        }
        false
    }

    fn handle_return(&mut self, q: &[f32; 4], now_ms: i64, next_axis_stage: i32) -> bool {
        if !self.has_still_ref {
            self.q_still_ref = *q;
            self.still_since_ms = now_ms;
            self.has_still_ref = true;
            return false;
        }
        if quat_math::angle_between(&self.q_still_ref, q) > Self::STILL_EPS_RAD {
            self.q_still_ref = *q;
            self.still_since_ms = now_ms;
            return false;
        }
        let still_dur = now_ms.wrapping_sub(self.still_since_ms);
        let near_start = quat_math::angle_between(&self.q_base, q) <= Self::RETURN_NEAR_RAD;
        let away_from_end = quat_math::angle_between(&self.q_step_end, q) >= Self::RETURN_AWAY_RAD;
        if (near_start && still_dur >= Self::RETURN_NEAR_HOLD_MS)
            || (away_from_end && still_dur >= Self::RETURN_STILL_HOLD_MS)
        {
            self.enter_stage(next_axis_stage, now_ms, true);
            return true;
        }
        false
    }

    fn finish_solve(&mut self) {
        let r = solve(&self.yaw_acc, &self.pitch_acc, &self.roll_acc);
        self.stage = if r.is_ok() {
            Self::STAGE_DONE
        } else {
            Self::STAGE_ERROR
        };
        self.result = Some(r);
    }
}

/// 3x3 实对称矩阵 Jacobi 特征分解（输出特征值与列主序特征向量）。
pub fn jacobi3x3(
    a00: f64,
    a01: f64,
    a02: f64,
    a11: f64,
    a12: f64,
    a22: f64,
    out_vals: &mut [f64; 3],
    out_vecs_col_major: &mut [f64; 9],
) {
    let mut a = [[a00, a01, a02], [a01, a11, a12], [a02, a12, a22]];
    let mut v = [[1.0f64, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..24 {
        let mut p = 0usize;
        let mut q = 1usize;
        let mut max_off = a[0][1].abs();
        if a[0][2].abs() > max_off {
            max_off = a[0][2].abs();
            p = 0;
            q = 2;
        }
        if a[1][2].abs() > max_off {
            max_off = a[1][2].abs();
            p = 1;
            q = 2;
        }
        if max_off < 1e-12 {
            break;
        }
        let app = a[p][p];
        let aqq = a[q][q];
        let apq = a[p][q];
        let tau = (aqq - app) / (2.0 * apq);
        let t = if tau >= 0.0 {
            1.0 / (tau + (1.0 + tau * tau).sqrt())
        } else {
            -1.0 / (-tau + (1.0 + tau * tau).sqrt())
        };
        let c = 1.0 / (1.0 + t * t).sqrt();
        let s = t * c;

        a[p][p] = app - t * apq;
        a[q][q] = aqq + t * apq;
        a[p][q] = 0.0;
        a[q][p] = 0.0;

        let r = 3 - p - q;
        let arp = a[r][p];
        let arq = a[r][q];
        a[r][p] = c * arp - s * arq;
        a[p][r] = a[r][p];
        a[r][q] = s * arp + c * arq;
        a[q][r] = a[r][q];

        for row in &mut v {
            let vip = row[p];
            let viq = row[q];
            row[p] = c * vip - s * viq;
            row[q] = s * vip + c * viq;
        }
    }
    for k in 0..3 {
        out_vals[k] = a[k][k];
        out_vecs_col_major[k * 3] = v[0][k];
        out_vecs_col_major[k * 3 + 1] = v[1][k];
        out_vecs_col_major[k * 3 + 2] = v[2][k];
    }
}

/// 编码为 SharedPreferences 单行字符串（w,x,y,z,orthoDeg,residualDeg）。
pub fn encode(r: Option<&CalibrationResult>) -> String {
    let Some(r) = r else {
        return String::new();
    };
    if !r.is_ok() || r.q_cal.len() < 4 {
        return String::new();
    }
    format!(
        "{},{},{},{},{},{}",
        java_format_fixed(r.q_cal[0], 6),
        java_format_fixed(r.q_cal[1], 6),
        java_format_fixed(r.q_cal[2], 6),
        java_format_fixed(r.q_cal[3], 6),
        java_format_fixed(r.ortho_deg, 2),
        java_format_fixed(r.residual_deg, 2),
    )
}

/// 解码已保存的校准字符串（兼容旧 5 字段与新 6 字段），损坏或空串返回 None。
pub fn decode(raw: Option<&str>) -> Option<CalibrationResult> {
    let raw = raw?;
    if raw.is_empty() {
        return None;
    }
    let trimmed = raw.trim_matches(|c: char| (c as u32) <= 0x20);
    let mut parts: Vec<&str> = trimmed.split(',').collect();
    while parts.last().map_or(false, |s| s.is_empty()) {
        parts.pop();
    }
    if parts.len() < 4 {
        return None;
    }
    let mut q = [0.0f32; 4];
    for (i, slot) in q.iter_mut().enumerate() {
        *slot = parse_java_f32(parts[i])?;
    }
    for v in q {
        if v.is_nan() || v.is_infinite() {
            return None;
        }
    }
    let norm2 = q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3];
    if norm2 < 0.5 || norm2 > 1.5 {
        return None;
    }
    quat_math::normalize(&mut q);
    let mut ortho = if parts.len() >= 5 {
        parse_java_f32(parts[4])?
    } else {
        90.0
    };
    if ortho.is_nan() || ortho.is_infinite() {
        ortho = 90.0;
    }
    let mut res_deg = if parts.len() >= 6 {
        parse_java_f32(parts[5])?
    } else {
        0.0
    };
    if res_deg.is_nan() || res_deg.is_infinite() {
        res_deg = 0.0;
    }
    let id = [1.0f32, 0.0, 0.0, 0.0];
    let corr_deg = java_to_degrees_f32(quat_math::angle_between(&id, &q) as f64);
    Some(CalibrationResult::new(
        ERR_OK, q, corr_deg, ortho, res_deg, 0.0, 0.0, 0.0,
    ))
}

/// Java `String.format(Locale.ROOT, "%.<d>f", (double) v)`：对精确十进制展开按 HALF_UP 舍入。
fn java_format_fixed(v: f32, d: usize) -> String {
    if v.is_nan() {
        return "NaN".to_string();
    }
    if v.is_infinite() {
        return if v.is_sign_negative() {
            "-Infinity".to_string()
        } else {
            "Infinity".to_string()
        };
    }
    let neg = v.is_sign_negative();
    let a = v.abs();
    let body = if a == 0.0 {
        let mut s = String::from("0");
        if d > 0 {
            s.push('.');
            for _ in 0..d {
                s.push('0');
            }
        }
        s
    } else {
        // Java Formatter 对 float 先加宽为 double，再按最短往返十进制数字输出并 HALF_UP 舍入。
        // Rust 的 {:e} 对 f64 同样给最短往返数字，这里把它还原为定位十进制并做进位。
        let s = format!("{:e}", a as f64);
        let (mant, exp) = s.split_once('e').unwrap();
        let e: i32 = exp.parse().unwrap();
        let digits: Vec<u8> = mant
            .bytes()
            .filter(|b| *b != b'.')
            .map(|b| b - b'0')
            .collect();
        let pos: i32 = e + 1; // digits[0] 的权重为 10^(pos-1)
        let k: i32 = pos + d as i32; // 保留到小数点后 d 位所需的数字个数
        let mut kept: Vec<u8> = Vec::new();
        let mut lo: i32 = 0; // kept[0] 对应的 digit 下标
        if k <= 0 {
            if k == 0 && digits[0] >= 5 {
                kept.push(1);
                lo = -1;
            }
        } else {
            let kk = k as usize;
            if kk >= digits.len() {
                kept.extend_from_slice(&digits);
            } else {
                kept.extend_from_slice(&digits[..kk]);
                if digits[kk] >= 5 {
                    let mut i = kept.len();
                    loop {
                        if i == 0 {
                            kept.insert(0, 1);
                            lo -= 1;
                            break;
                        }
                        i -= 1;
                        if kept[i] == 9 {
                            kept[i] = 0;
                        } else {
                            kept[i] += 1;
                            break;
                        }
                    }
                }
            }
        }
        let digit_at = |idx: i32| -> u8 {
            let off = idx - lo;
            if off >= 0 && (off as usize) < kept.len() {
                kept[off as usize]
            } else {
                0
            }
        };
        let mut out = String::new();
        if lo <= pos - 1 {
            for idx in lo..=pos - 1 {
                out.push((b'0' + digit_at(idx)) as char);
            }
        } else {
            out.push('0');
        }
        if d > 0 {
            out.push('.');
            for idx in pos..pos + d as i32 {
                out.push((b'0' + digit_at(idx)) as char);
            }
        }
        out
    };
    if neg { format!("-{}", body) } else { body }
}

/// Java `Float.parseFloat` 的常用子集：十进制/科学计数/十六进制浮点/NaN/Infinity/类型后缀。
fn parse_java_f32(tok: &str) -> Option<f32> {
    let s = tok.trim_matches(|c: char| (c as u32) <= 0x20);
    if s.is_empty() {
        return None;
    }
    let mut t = s;
    if let Some(last) = t.as_bytes().last() {
        if matches!(last, b'f' | b'F' | b'd' | b'D') {
            t = &t[..t.len() - 1];
        }
    }
    let (neg, body) = if let Some(rest) = t.strip_prefix('+') {
        (false, rest)
    } else if let Some(rest) = t.strip_prefix('-') {
        (true, rest)
    } else {
        (false, t)
    };
    if body == "NaN" {
        return Some(f32::NAN);
    }
    if body == "Infinity" {
        return Some(if neg {
            f32::NEG_INFINITY
        } else {
            f32::INFINITY
        });
    }
    if let Some(hex) = body.strip_prefix("0x").or_else(|| body.strip_prefix("0X")) {
        return parse_hex_float(neg, hex);
    }
    if !t
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.' | b'e' | b'E'))
    {
        return None;
    }
    t.parse::<f32>().ok()
}

fn parse_hex_float(neg: bool, body: &str) -> Option<f32> {
    let mut mantissa: f64 = 0.0;
    let mut seen_digit = false;
    let mut frac_digits: i32 = 0;
    let mut in_frac = false;
    let mut idx = 0usize;
    let bytes = body.as_bytes();
    while idx < bytes.len() {
        let b = bytes[idx];
        if b == b'.' {
            if in_frac {
                return None;
            }
            in_frac = true;
            idx += 1;
            continue;
        }
        let digit = match b {
            b'0'..=b'9' => (b - b'0') as f64,
            b'a'..=b'f' => (b - b'a' + 10) as f64,
            b'A'..=b'F' => (b - b'A' + 10) as f64,
            _ => break,
        };
        seen_digit = true;
        mantissa = mantissa * 16.0 + digit;
        if in_frac {
            frac_digits += 1;
        }
        idx += 1;
    }
    if !seen_digit || idx >= bytes.len() || !matches!(bytes[idx], b'p' | b'P') {
        return None;
    }
    idx += 1;
    let exp_str = &body[idx..];
    if exp_str.is_empty() {
        return None;
    }
    let exp: i32 = exp_str.parse().ok()?;
    let mut adj = exp.saturating_sub(frac_digits.saturating_mul(4));
    if adj > 1200 {
        adj = 1200;
    }
    if adj < -1200 {
        adj = -1200;
    }
    let val = mantissa * 2.0f64.powi(adj);
    let val = val as f32;
    Some(if neg { -val } else { val })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn perfect_acc(axis: [f32; 3]) -> AxisAccumulator {
        let mut acc = AxisAccumulator::new();
        for deg in [5.0f32, 10.0, 15.0, 20.0, 26.0, 30.0] {
            let rad = java_to_radians_f32(deg);
            acc.add_rot_vec(axis[0] * rad, axis[1] * rad, axis[2] * rad, false);
        }
        assert!(acc.lock_first_direction());
        for deg in [5.0f32, 10.0, 15.0, 20.0, 26.0, 30.0] {
            let rad = java_to_radians_f32(deg);
            acc.add_rot_vec(-axis[0] * rad, -axis[1] * rad, -axis[2] * rad, true);
        }
        acc
    }

    #[test]
    fn constants_match_java_contract() {
        assert_eq!(
            (
                ERR_OK,
                ERR_YAW_TOO_SMALL,
                ERR_PITCH_TOO_SMALL,
                ERR_ROLL_TOO_SMALL,
                ERR_YAW_NOISY,
                ERR_PITCH_NOISY,
                ERR_ROLL_NOISY,
                ERR_NOT_ORTHOGONAL,
                ERR_HANDEDNESS
            ),
            (0, 1, 2, 3, 4, 5, 6, 7, 8)
        );
        assert_eq!(
            (
                TARGET_YAW_DEG,
                TARGET_PITCH_DEG,
                TARGET_ROLL_DEG,
                MIN_YAW_DEG,
                MIN_PITCH_DEG,
                MIN_ROLL_DEG
            ),
            (26.0, 20.0, 16.0, 14.0, 12.0, 10.0)
        );
        assert_eq!(
            (
                Session::STAGE_IDLE,
                Session::STAGE_YAW_POS,
                Session::STAGE_YAW_NEG,
                Session::STAGE_RETURN_1,
                Session::STAGE_PITCH_POS,
                Session::STAGE_PITCH_NEG,
                Session::STAGE_RETURN_2,
                Session::STAGE_ROLL_POS,
                Session::STAGE_ROLL_NEG,
                Session::STAGE_DONE,
                Session::STAGE_ERROR
            ),
            (0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10)
        );
    }

    #[test]
    fn jacobi_diagonal_and_rotation() {
        let mut vals = [0.0; 3];
        let mut vecs = [0.0; 9];
        jacobi3x3(3.0, 0.0, 0.0, 2.0, 0.0, 1.0, &mut vals, &mut vecs);
        assert_eq!(vals, [3.0, 2.0, 1.0]);
        assert_eq!(vecs, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn accumulator_too_few_and_tiny_angles() {
        let mut acc = AxisAccumulator::new();
        acc.add_rot_vec(0.0, 0.01, 0.0, false);
        acc.add_rot_vec(0.0, 0.02, 0.0, false);
        assert_eq!(acc.get_sample_count(), 0);
        assert_eq!(acc.get_pos_count(), 0);
        assert!(!acc.lock_first_direction());
        let mut out = [9.0; 3];
        assert_eq!(acc.fit_axis(&mut out), 0.0);
        assert_eq!(out, [0.0; 3]);
    }

    #[test]
    fn solve_identity_axes_is_ok() {
        let yaw = perfect_acc([0.0, 1.0, 0.0]);
        let pitch = perfect_acc([-1.0, 0.0, 0.0]);
        let roll = perfect_acc([0.0, 0.0, 1.0]);
        let r = solve(&yaw, &pitch, &roll);
        assert_eq!(r.error, ERR_OK);
        assert!(r.is_ok());
        assert!(r.correction_deg.abs() < 1e-3, "corr={}", r.correction_deg);
        assert!(r.residual_deg.abs() < 1e-3, "res={}", r.residual_deg);
        assert!((r.ortho_deg - 90.0).abs() < 1e-3, "ortho={}", r.ortho_deg);
    }

    #[test]
    fn solve_error_branches() {
        let empty = AxisAccumulator::new();
        let yaw = perfect_acc([0.0, 1.0, 0.0]);
        let pitch = perfect_acc([-1.0, 0.0, 0.0]);
        let roll = perfect_acc([0.0, 0.0, 1.0]);
        assert_eq!(solve(&empty, &pitch, &roll).error, ERR_YAW_TOO_SMALL);
        assert_eq!(solve(&yaw, &empty, &roll).error, ERR_PITCH_TOO_SMALL);
        assert_eq!(solve(&yaw, &pitch, &empty).error, ERR_ROLL_TOO_SMALL);
        // 全部绕同一轴：线性度足够但夹角非正交
        let same = perfect_acc([0.0, 1.0, 0.0]);
        let r = solve(&yaw, &same, &roll);
        assert_eq!(r.error, ERR_NOT_ORTHOGONAL);
        // 左手系：roll 轴取反
        let flipped = perfect_acc([0.0, 0.0, -1.0]);
        let r = solve(&yaw, &pitch, &flipped);
        assert_eq!(r.error, ERR_HANDEDNESS);
    }

    #[test]
    fn encode_half_up_and_decode_roundtrip() {
        let r = CalibrationResult::new(
            ERR_OK,
            [0.5, 0.5, 0.5, 0.5],
            0.007_812_5,
            90.125,
            0.125,
            0.0,
            0.0,
            0.0,
        );
        let s = encode(Some(&r));
        assert_eq!(s, "0.500000,0.500000,0.500000,0.500000,90.13,0.13");
        let d = decode(Some(&s)).expect("decode");
        assert!(d.is_ok());
        assert_eq!(d.ortho_deg, 90.13);
        assert_eq!(d.residual_deg, 0.13);
        assert_eq!(encode(None), "");
        assert_eq!(
            encode(Some(&CalibrationResult::fail(
                ERR_HANDEDNESS,
                0.0,
                0.0,
                0.0,
                0.0
            ))),
            ""
        );
    }

    #[test]
    fn decode_rejects_and_defaults() {
        assert!(decode(None).is_none());
        assert!(decode(Some("")).is_none());
        assert!(decode(Some("1,2,3")).is_none());
        assert!(decode(Some("NaN,0,0,0")).is_none());
        assert!(decode(Some("2,0,0,0")).is_none());
        let d = decode(Some(" 1.0 , 0.0 , 0.0 , 0.0 , NaN , Infinity ")).unwrap();
        assert_eq!(d.ortho_deg, 90.0);
        assert_eq!(d.residual_deg, 0.0);
        assert_eq!(d.q_cal, [1.0, 0.0, 0.0, 0.0]);
        let legacy = decode(Some("1,0,0,0")).unwrap();
        assert_eq!(legacy.ortho_deg, 90.0);
        assert_eq!(legacy.residual_deg, 0.0);
        assert!(decode(Some("0x1p-1,0,0,0.8660254")).is_some());
        assert!(decode(Some("1.0f,0d,0,0")).is_some());
    }

    #[test]
    fn session_starts_idle_and_cancel_resets() {
        let mut s = Session::new();
        assert_eq!(s.get_stage(), Session::STAGE_IDLE);
        assert!(!s.is_running());
        s.start(1000);
        assert_eq!(s.get_stage(), Session::STAGE_YAW_POS);
        assert!(s.is_running());
        assert_eq!(s.get_step_target_deg(), TARGET_YAW_DEG);
        s.cancel();
        assert_eq!(s.get_stage(), Session::STAGE_IDLE);
        assert!(!s.is_running());
        assert!(!s.advance_manually(2000));
    }

    /// 绕 Y 轴偏航 `deg` 度的四元数（w, x, y, z）。
    fn yaw_quat(deg: f32) -> [f32; 4] {
        let half = (deg as f64) * std::f64::consts::PI / 360.0;
        [half.cos() as f32, 0.0, half.sin() as f32, 0.0]
    }

    #[test]
    fn session_jump_guard_rejects_and_resyncs_q_prev() {
        // Java onSample: hasPrev && angleBetween(qPrev, qRawRel) > 28° 时只
        // arraycopy(qRawRel -> qPrev) 并 return false；hasPrev 保持 true，
        // stage/qBase/各累加器/reachedSinceMs 都不动。这里的跳变帧选在若按
        // 有效样本处理就会满足目标 + 保持时间并推进到 STAGE_YAW_NEG 的时刻。
        let mut s = Session::new();
        s.start(0);
        assert_eq!(s.get_stage(), Session::STAGE_YAW_POS);
        let id = [1.0f32, 0.0, 0.0, 0.0];
        // 过 SETTLE_MS 后的首帧：建 qPrev 与 qBase，尚不进入累加。
        assert!(!s.on_sample(&id, 300));
        assert!(s.has_prev && s.has_base);
        assert_eq!(s.q_base, id);
        assert_eq!(s.yaw_acc.get_sample_count(), 0);
        // 10°：与上一帧差 10°，正常累加（n=1, pos=1）。
        let q10 = yaw_quat(10.0);
        assert!(!s.on_sample(&q10, 310));
        assert_eq!(s.yaw_acc.get_sample_count(), 1);
        assert_eq!(s.yaw_acc.get_pos_count(), 1);
        // 28°：与上一帧差 18°，正常累加；达到 26° 目标，记录 reachedSinceMs。
        let q28 = yaw_quat(28.0);
        assert!(!s.on_sample(&q28, 320));
        assert_eq!(s.get_stage(), Session::STAGE_YAW_POS);
        assert_eq!(s.yaw_acc.get_sample_count(), 2);
        assert_eq!(s.yaw_acc.get_pos_count(), 2);
        assert!(s.yaw_acc.get_pos_peak_deg() >= TARGET_YAW_DEG);
        assert_eq!(s.reached_since_ms, 320);
        assert_eq!(s.q_prev, q28);
        let peak_bits = s.yaw_acc.pos_peak_rad.to_bits();

        // 65°：与 qPrev(28°) 差 37° > 28° 跳变保护；此刻距 reachedSinceMs
        // 已 200ms，若未被拦截会进入 STAGE_YAW_NEG 并返回 true。
        let q65 = yaw_quat(65.0);
        assert!(quat_math::angle_between(&q28, &q65) > Session::JUMP_GUARD_RAD);
        assert!(!s.on_sample(&q65, 520));
        // 阶段与保持计时均未推进。
        assert_eq!(s.get_stage(), Session::STAGE_YAW_POS);
        assert_eq!(s.reached_since_ms, 320);
        // qPrev 已同步为新方向，hasPrev 仍为 true，qBase 未被改写。
        assert_eq!(s.q_prev, q65);
        assert!(s.has_prev);
        assert_eq!(s.q_base, id);
        // 未被当成有效样本：累加计数、峰值、求解结果都不变。
        assert_eq!(s.yaw_acc.get_sample_count(), 2);
        assert_eq!(s.yaw_acc.get_pos_count(), 2);
        assert_eq!(s.yaw_acc.pos_peak_rad.to_bits(), peak_bits);
        assert!(s.result().is_none());

        // 70°：只比新 qPrev(65°) 晚 5°，通过保护并被正常接收；此时才推进。
        // 若 qPrev 没有更新，70°-28°=42° 仍会被拦截，计数不会增加。
        let q70 = yaw_quat(70.0);
        assert!(quat_math::angle_between(&q65, &q70) <= Session::JUMP_GUARD_RAD);
        assert!(s.on_sample(&q70, 530));
        assert_eq!(s.get_stage(), Session::STAGE_YAW_NEG);
        assert_eq!(s.yaw_acc.get_sample_count(), 3);
        assert_eq!(s.yaw_acc.get_pos_count(), 3);
        assert_eq!(s.q_prev, q70);
    }

    #[test]
    fn decode_five_field_legacy_matches_java() {
        // 旧 5 字段: w,x,y,z,orthoDeg。第 5 字段是 orthoDeg（可为 0 或负数，
        // 只拒绝 NaN/±Inf 并回退 90）；缺第 6 字段时 residualDeg 固定默认 0。
        let d = decode(Some("1,0,0,0,0")).expect("5 字段 ortho=0 应被接受");
        assert_eq!(d.error, ERR_OK);
        assert!(d.is_ok());
        assert_eq!(d.q_cal, [1.0, 0.0, 0.0, 0.0]);
        assert_eq!(d.ortho_deg.to_bits(), 0.0f32.to_bits());
        assert_eq!(d.residual_deg.to_bits(), 0.0f32.to_bits());
        assert_eq!(d.correction_deg, 0.0);
        assert_eq!(
            (d.yaw_span_deg, d.pitch_span_deg, d.roll_span_deg),
            (0.0, 0.0, 0.0)
        );

        let d = decode(Some("1,0,0,0,73.5")).expect("5 字段 ortho=73.5");
        assert_eq!(d.ortho_deg, 73.5);
        assert_eq!(d.residual_deg, 0.0);
        let d = decode(Some("1,0,0,0,-12.5")).expect("有限负 ortho 不钳制");
        assert_eq!(d.ortho_deg, -12.5);
        assert_eq!(d.residual_deg, 0.0);

        // 非有限 ortho 回退 90，residual 仍默认 0。
        for raw in ["1,0,0,0,NaN", "1,0,0,0,Infinity", "1,0,0,0,-Infinity"] {
            let d = decode(Some(raw)).expect("非有限 ortho 应回退而非拒绝");
            assert_eq!(d.ortho_deg, 90.0, "raw={raw}");
            assert_eq!(d.residual_deg, 0.0, "raw={raw}");
            assert_eq!(d.q_cal, [1.0, 0.0, 0.0, 0.0]);
        }

        // Java String.split(",") 丢弃末尾空串：尾部逗号等价于 4 字段旧格式。
        let d = decode(Some("1,0,0,0,")).expect("尾逗号等价 4 字段");
        assert_eq!(d.ortho_deg, 90.0);
        assert_eq!(d.residual_deg, 0.0);

        // 四元数归一化容差 [0.5,1.5] 在 5 字段路径同样生效。
        let d = decode(Some("0.8,0,0,0,73.5")).expect("norm²=0.64 在容差内");
        assert_eq!(d.q_cal, [1.0, 0.0, 0.0, 0.0]);
        assert_eq!(d.ortho_deg, 73.5);
        assert_eq!(d.correction_deg, 0.0);
        assert!(decode(Some("0.6,0,0,0,73.5")).is_none());
        assert!(decode(Some("1.3,0,0,0,73.5")).is_none());

        // 损坏的第 5 字段（非数字/空槽）按 NumberFormatException ⇒ null。
        assert!(decode(Some("1,0,0,0,abc")).is_none());
        assert!(decode(Some("1,0,0,0,,0")).is_none());
        assert!(decode(Some("NaN,0,0,0,73.5")).is_none());
    }
}
