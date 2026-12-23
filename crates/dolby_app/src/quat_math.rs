//! 四元数与姿态数学工具，迁移自 `app/src/org/lunaris/dolby/headtrack/QuatMath.java`。
//!
//! Java → Rust 名称映射（17 个 public static 方法，原任务描述的「14 个」为概数）：
//!
//! | Java | Rust |
//! |---|---|
//! | `identity(float[] q)` | `identity(q: &mut [f32])` |
//! | `normalize(float[] q)` | `normalize(q: &mut [f32])` |
//! | `fromHeadTrackerVec(float rx, float ry, float rz, float[] out)` | `from_head_tracker_vec(rx, ry, rz, out)` |
//! | `toHeadTrackerVec(float[] q, float[] outVec3)` | `to_head_tracker_vec(q, out_vec3)` |
//! | `fromAxisAngleVec(float vx, float vy, float vz, float[] out)` | `from_axis_angle_vec(vx, vy, vz, out)` |
//! | `toAxisAngleVec(float[] q, float[] outVec3)` | `to_axis_angle_vec(q, out_vec3)` |
//! | `conjugateTransform(float[] qCal, float[] qMeas, float[] out)` | `conjugate_transform(q_cal, q_meas, out)` |
//! | `fromEulerDeg(float yawDeg, float pitchDeg, float rollDeg, float[] out)` | `from_euler_deg(yaw_deg, pitch_deg, roll_deg, out)` |
//! | `conjugate(float[] q, float[] out)` | `conjugate(q, out)` |
//! | `multiply(float[] a, float[] b, float[] out)` | `multiply(a, b, out)` |
//! | `relative(float[] ref, float[] cur, float[] out)` | `relative(ref_q, cur, out)` |
//! | `slerp(float[] a, float[] b, float t, float[] out)` | `slerp(a, b, t, out)` |
//! | `fromMatrix3(float[] m, float[] out)` | `from_matrix3(m, out)` |
//! | `toMatrix3(float[] q, float[] m)` | `to_matrix3(q, m)` |
//! | `toEulerDeg(float[] q, float[] outDeg)` | `to_euler_deg(q, out_deg)` |
//! | `angleBetween(float[] a, float[] b)` | `angle_between(a, b) -> f32` |
//! | `clamp(float v, float lo, float hi)` | `clamp(v, lo, hi) -> f32` |
//!
//! 精度约定：Java `Math.sqrt/sin/cos/atan2/asin/acos/toRadians/toDegrees` 全部以
//! `double` 计算并（按调用点）cast 回 `float`；因此 Rust 统一使用 f64 中间计算再
//! `as f32`，而不是 `f32::sqrt/sin/...`，逐调用点与 Java 保持一致。
//! 参数类型保持 f32，不升 f64 提精。

const RAD_PER_DEG: f64 = std::f64::consts::PI / 180.0;
const DEG_PER_RAD: f64 = 180.0 / std::f64::consts::PI;

/// Java `Math.min(float, float)`：任一 NaN 返回 NaN，其余按 IEEE 比较（-0.0 < +0.0）。
#[inline]
pub(crate) fn java_min_f32(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() {
        f32::NAN
    } else if a < b {
        a
    } else if a > b {
        b
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() || b.is_sign_negative() {
            -0.0
        } else {
            0.0
        }
    } else {
        a
    }
}

/// Java `Math.max(float, float)`：任一 NaN 返回 NaN。
#[inline]
pub(crate) fn java_max_f32(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() {
        f32::NAN
    } else if a > b {
        a
    } else if a < b {
        b
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_positive() || b.is_sign_positive() {
            0.0
        } else {
            -0.0
        }
    } else {
        a
    }
}

/// Java `Math.sqrt(double)` 作用于 f32 表达式后 cast 回 float。
#[inline]
fn sqrt_f64_to_f32(v: f32) -> f32 {
    (v as f64).sqrt() as f32
}

pub fn identity(q: &mut [f32]) {
    q[0] = 1.0;
    q[1] = 0.0;
    q[2] = 0.0;
    q[3] = 0.0;
}

pub fn normalize(q: &mut [f32]) {
    let n = sqrt_f64_to_f32(q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]);
    if n < 1e-6 {
        identity(q);
        return;
    }
    let inv = 1.0 / n;
    q[0] *= inv;
    q[1] *= inv;
    q[2] *= inv;
    q[3] *= inv;
}

pub fn from_head_tracker_vec(rx: f32, ry: f32, rz: f32, out: &mut [f32]) {
    let wx = -ry;
    let wy = rz;
    let wz = -rx;
    from_axis_angle_vec(wx, wy, wz, out);
}

pub fn to_head_tracker_vec(q: &[f32], out_vec3: &mut [f32]) {
    let mut w = q[0];
    let mut x = q[1];
    let mut y = q[2];
    let mut z = q[3];
    if w < 0.0 {
        w = -w;
        x = -x;
        y = -y;
        z = -z;
    }
    let sin_half = sqrt_f64_to_f32(x * x + y * y + z * z);
    if sin_half < 1e-6 {
        out_vec3[0] = 0.0;
        out_vec3[1] = 0.0;
        out_vec3[2] = 0.0;
        return;
    }
    let angle = 2.0 * ((sin_half as f64).atan2(w as f64) as f32);
    let s = angle / sin_half;
    let wx = x * s;
    let wy = y * s;
    let wz = z * s;
    out_vec3[0] = -wz;
    out_vec3[1] = -wx;
    out_vec3[2] = wy;
}

pub fn from_axis_angle_vec(vx: f32, vy: f32, vz: f32, out: &mut [f32]) {
    let angle = sqrt_f64_to_f32(vx * vx + vy * vy + vz * vz);
    if angle < 1e-6 {
        identity(out);
        return;
    }
    let half = 0.5 * angle;
    let s = ((half as f64).sin() as f32) / angle;
    out[0] = (half as f64).cos() as f32;
    out[1] = vx * s;
    out[2] = vy * s;
    out[3] = vz * s;
    normalize(out);
}

pub fn to_axis_angle_vec(q: &[f32], out_vec3: &mut [f32]) {
    let mut w = q[0];
    let mut x = q[1];
    let mut y = q[2];
    let mut z = q[3];
    if w < 0.0 {
        w = -w;
        x = -x;
        y = -y;
        z = -z;
    }
    let sin_half = sqrt_f64_to_f32(x * x + y * y + z * z);
    if sin_half < 1e-6 {
        out_vec3[0] = 0.0;
        out_vec3[1] = 0.0;
        out_vec3[2] = 0.0;
        return;
    }
    let angle = 2.0 * ((sin_half as f64).atan2(w as f64) as f32);
    let s = angle / sin_half;
    out_vec3[0] = x * s;
    out_vec3[1] = y * s;
    out_vec3[2] = z * s;
}

pub fn conjugate_transform(q_cal: &[f32], q_meas: &[f32], out: &mut [f32]) {
    let cw = q_cal[0];
    let cx = q_cal[1];
    let cy = q_cal[2];
    let cz = q_cal[3];
    let mw = q_meas[0];
    let mx = q_meas[1];
    let my = q_meas[2];
    let mz = q_meas[3];
    let tw = cw * mw - cx * mx - cy * my - cz * mz;
    let tx = cw * mx + cx * mw + cy * mz - cz * my;
    let ty = cw * my - cx * mz + cy * mw + cz * mx;
    let tz = cw * mz + cx * my - cy * mx + cz * mw;
    out[0] = tw * cw + tx * cx + ty * cy + tz * cz;
    out[1] = -tw * cx + tx * cw - ty * cz + tz * cy;
    out[2] = -tw * cy + tx * cz + ty * cw - tz * cx;
    out[3] = -tw * cz - tx * cy + ty * cx + tz * cw;
    normalize(out);
}

pub fn from_euler_deg(yaw_deg: f32, pitch_deg: f32, roll_deg: f32, out: &mut [f32]) {
    let hy = yaw_deg as f64 * RAD_PER_DEG * 0.5;
    let hp = pitch_deg as f64 * RAD_PER_DEG * 0.5;
    let hr = -(roll_deg as f64) * RAD_PER_DEG * 0.5;
    let cy = hy.cos() as f32;
    let sy = hy.sin() as f32;
    let cp = hp.cos() as f32;
    let sp = hp.sin() as f32;
    let cr = hr.cos() as f32;
    let sr = hr.sin() as f32;
    out[0] = cy * cp * cr + sy * sp * sr;
    out[1] = cy * sp * cr + sy * cp * sr;
    out[2] = sy * cp * cr - cy * sp * sr;
    out[3] = cy * cp * sr - sy * sp * cr;
    normalize(out);
}

pub fn conjugate(q: &[f32], out: &mut [f32]) {
    out[0] = q[0];
    out[1] = -q[1];
    out[2] = -q[2];
    out[3] = -q[3];
}

pub fn multiply(a: &[f32], b: &[f32], out: &mut [f32]) {
    let w = a[0] * b[0] - a[1] * b[1] - a[2] * b[2] - a[3] * b[3];
    let x = a[0] * b[1] + a[1] * b[0] + a[2] * b[3] - a[3] * b[2];
    let y = a[0] * b[2] - a[1] * b[3] + a[2] * b[0] + a[3] * b[1];
    let z = a[0] * b[3] + a[1] * b[2] - a[2] * b[1] + a[3] * b[0];
    out[0] = w;
    out[1] = x;
    out[2] = y;
    out[3] = z;
}

pub fn relative(ref_q: &[f32], cur: &[f32], out: &mut [f32]) {
    let rw = ref_q[0];
    let rx = -ref_q[1];
    let ry = -ref_q[2];
    let rz = -ref_q[3];
    let w = rw * cur[0] - rx * cur[1] - ry * cur[2] - rz * cur[3];
    let x = rw * cur[1] + rx * cur[0] + ry * cur[3] - rz * cur[2];
    let y = rw * cur[2] - rx * cur[3] + ry * cur[0] + rz * cur[1];
    let z = rw * cur[3] + rx * cur[2] - ry * cur[1] + rz * cur[0];
    out[0] = w;
    out[1] = x;
    out[2] = y;
    out[3] = z;
    normalize(out);
}

pub fn slerp(a: &[f32], b: &[f32], t: f32, out: &mut [f32]) {
    let mut dot = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
    let mut bw = b[0];
    let mut bx = b[1];
    let mut by = b[2];
    let mut bz = b[3];
    if dot < 0.0 {
        dot = -dot;
        bw = -bw;
        bx = -bx;
        by = -by;
        bz = -bz;
    }
    let (s0, s1) = if dot > 0.9995 {
        (1.0 - t, t)
    } else {
        let theta = java_min_f64(dot as f64, 1.0).acos();
        let sin_t = theta.sin();
        (
            (((1.0 - t as f64) * theta).sin() / sin_t) as f32,
            (((t as f64) * theta).sin() / sin_t) as f32,
        )
    };
    out[0] = s0 * a[0] + s1 * bw;
    out[1] = s0 * a[1] + s1 * bx;
    out[2] = s0 * a[2] + s1 * by;
    out[3] = s0 * a[3] + s1 * bz;
    normalize(out);
}

#[inline]
pub(crate) fn java_min_f64(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a < b {
        a
    } else if a > b {
        b
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() || b.is_sign_negative() {
            -0.0
        } else {
            0.0
        }
    } else {
        a
    }
}

pub fn from_matrix3(m: &[f32], out: &mut [f32]) {
    let tr = m[0] + m[4] + m[8];
    if tr > 0.0 {
        let s = 2.0 * sqrt_f64_to_f32(tr + 1.0);
        out[0] = 0.25 * s;
        out[1] = (m[7] - m[5]) / s;
        out[2] = (m[2] - m[6]) / s;
        out[3] = (m[3] - m[1]) / s;
    } else if m[0] > m[4] && m[0] > m[8] {
        let s = 2.0 * sqrt_f64_to_f32(java_max_f32(1e-12, 1.0 + m[0] - m[4] - m[8]));
        out[0] = (m[7] - m[5]) / s;
        out[1] = 0.25 * s;
        out[2] = (m[1] + m[3]) / s;
        out[3] = (m[2] + m[6]) / s;
    } else if m[4] > m[8] {
        let s = 2.0 * sqrt_f64_to_f32(java_max_f32(1e-12, 1.0 + m[4] - m[0] - m[8]));
        out[0] = (m[2] - m[6]) / s;
        out[1] = (m[1] + m[3]) / s;
        out[2] = 0.25 * s;
        out[3] = (m[5] + m[7]) / s;
    } else {
        let s = 2.0 * sqrt_f64_to_f32(java_max_f32(1e-12, 1.0 + m[8] - m[0] - m[4]));
        out[0] = (m[3] - m[1]) / s;
        out[1] = (m[2] + m[6]) / s;
        out[2] = (m[5] + m[7]) / s;
        out[3] = 0.25 * s;
    }
    if out[0] < 0.0 {
        out[0] = -out[0];
        out[1] = -out[1];
        out[2] = -out[2];
        out[3] = -out[3];
    }
    normalize(out);
}

pub fn to_matrix3(q: &[f32], m: &mut [f32]) {
    let w = q[0];
    let x = q[1];
    let y = q[2];
    let z = q[3];
    let xx = x * x;
    let yy = y * y;
    let zz = z * z;
    let xy = x * y;
    let xz = x * z;
    let yz = y * z;
    let wx = w * x;
    let wy = w * y;
    let wz = w * z;
    m[0] = 1.0 - 2.0 * (yy + zz);
    m[1] = 2.0 * (xy - wz);
    m[2] = 2.0 * (xz + wy);
    m[3] = 2.0 * (xy + wz);
    m[4] = 1.0 - 2.0 * (xx + zz);
    m[5] = 2.0 * (yz - wx);
    m[6] = 2.0 * (xz - wy);
    m[7] = 2.0 * (yz + wx);
    m[8] = 1.0 - 2.0 * (xx + yy);
}

pub fn to_euler_deg(q: &[f32], out_deg: &mut [f32]) {
    let mut m = [0.0f32; 9];
    to_matrix3(q, &mut m);
    let sin_p = clamp(-m[5], -1.0, 1.0);
    let pitch = ((sin_p as f64).asin() * DEG_PER_RAD) as f32;
    let (yaw, roll) = if sin_p.abs() < 0.999 {
        (
            ((m[2] as f64).atan2(m[8] as f64) * DEG_PER_RAD) as f32,
            -((m[3] as f64).atan2(m[4] as f64) * DEG_PER_RAD) as f32,
        )
    } else {
        (
            (((-m[6]) as f64).atan2(m[0] as f64) * DEG_PER_RAD) as f32,
            0.0,
        )
    };
    out_deg[0] = yaw;
    out_deg[1] = pitch;
    out_deg[2] = roll;
}

pub fn angle_between(a: &[f32], b: &[f32]) -> f32 {
    let dot = (a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]).abs();
    (2.0 * (clamp(dot, 0.0, 1.0) as f64).acos()) as f32
}

pub fn clamp(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo { lo } else { java_min_f32(v, hi) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q_eq(a: &[f32], b: &[f32]) {
        assert_eq!(a.len(), b.len());
        for (i, (x, y)) in a.iter().zip(b.iter()).enumerate() {
            assert_eq!(
                canonical_bits(*x),
                canonical_bits(*y),
                "component {i}: {x} vs {y}"
            );
        }
    }

    fn canonical_bits(v: f32) -> u32 {
        if v.is_nan() {
            f32::NAN.to_bits()
        } else {
            v.to_bits()
        }
    }

    #[test]
    fn identity_sets_unit_quaternion() {
        let mut q = [2.0, 3.0, -4.0, 5.0];
        identity(&mut q);
        q_eq(&q, &[1.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn normalize_unit_and_non_unit() {
        let mut q = [2.0, 0.0, 0.0, 0.0];
        normalize(&mut q);
        q_eq(&q, &[1.0, 0.0, 0.0, 0.0]);
        let mut q2 = [0.0, 3.0, 4.0, 0.0];
        normalize(&mut q2);
        q_eq(&q2, &[0.0, 0.6, 0.8, 0.0]);
    }

    #[test]
    fn normalize_zero_vector_returns_identity() {
        let mut q = [0.0; 4];
        normalize(&mut q);
        q_eq(&q, &[1.0, 0.0, 0.0, 0.0]);
        let mut tiny = [1e-8, 0.0, 0.0, 0.0];
        normalize(&mut tiny);
        q_eq(&tiny, &[1.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn multiply_associative_and_identity() {
        let a = [0.8, 0.1, 0.2, 0.3];
        let b = [0.7, -0.2, 0.4, 0.1];
        let c = [0.6, 0.3, -0.1, 0.2];
        let mut ab = [0.0; 4];
        let mut abc1 = [0.0; 4];
        let mut bc = [0.0; 4];
        let mut abc2 = [0.0; 4];
        multiply(&a, &b, &mut ab);
        multiply(&ab, &c, &mut abc1);
        multiply(&b, &c, &mut bc);
        multiply(&a, &bc, &mut abc2);
        for i in 0..4 {
            assert!((abc1[i] - abc2[i]).abs() < 1e-6);
        }
        let mut id = [0.0; 4];
        identity(&mut id);
        let mut out = [0.0; 4];
        multiply(&id, &a, &mut out);
        q_eq(&out, &a);
    }

    #[test]
    fn multiply_allows_overlap_with_inputs() {
        let mut a = [0.8, 0.1, 0.2, 0.3];
        let b = [0.7, -0.2, 0.4, 0.1];
        let mut expected = [0.0; 4];
        multiply(&a, &b, &mut expected);
        let a_copy = a;
        multiply(&a_copy, &b, &mut a);
        q_eq(&a, &expected);
    }

    #[test]
    fn conjugate_is_inverse_for_unit_quaternion() {
        let mut q = [0.8, 0.3, -0.4, 0.2];
        normalize(&mut q);
        let mut conj = [0.0; 4];
        conjugate(&q, &mut conj);
        let mut prod = [0.0; 4];
        multiply(&q, &conj, &mut prod);
        for (a, b) in prod.iter().zip([1.0, 0.0, 0.0, 0.0].iter()) {
            assert!((a - b).abs() < 1e-6, "{prod:?}");
        }
    }

    #[test]
    fn head_tracker_vec_roundtrip() {
        let v = [0.35, -0.6, 0.25];
        let mut q = [0.0; 4];
        from_head_tracker_vec(v[0], v[1], v[2], &mut q);
        let mut back = [0.0; 3];
        to_head_tracker_vec(&q, &mut back);
        for i in 0..3 {
            assert!((back[i] - v[i]).abs() < 1e-5, "{back:?} vs {v:?}");
        }
    }

    #[test]
    fn axis_angle_vec_roundtrip_and_zero() {
        let mut q = [0.0; 4];
        from_axis_angle_vec(0.2, -0.5, 0.3, &mut q);
        let mut back = [0.0; 3];
        to_axis_angle_vec(&q, &mut back);
        for (a, b) in back.iter().zip([0.2, -0.5, 0.3].iter()) {
            assert!((a - b).abs() < 1e-5);
        }
        from_axis_angle_vec(0.0, 0.0, 0.0, &mut q);
        q_eq(&q, &[1.0, 0.0, 0.0, 0.0]);
        to_axis_angle_vec(&q, &mut back);
        q_eq(&back, &[0.0, 0.0, 0.0]);
    }

    #[test]
    fn euler_deg_roundtrip() {
        let euler = [25.0f32, -12.0, 8.0];
        let mut q = [0.0; 4];
        from_euler_deg(euler[0], euler[1], euler[2], &mut q);
        let mut back = [0.0; 3];
        to_euler_deg(&q, &mut back);
        for (a, b) in back.iter().zip(euler.iter()) {
            assert!((a - b).abs() < 1e-4, "{back:?} vs {euler:?}");
        }
    }

    #[test]
    fn matrix3_roundtrip() {
        let mut q = [0.8, 0.3, -0.4, 0.2];
        normalize(&mut q);
        let mut m = [0.0; 9];
        to_matrix3(&q, &mut m);
        let mut back = [0.0; 4];
        from_matrix3(&m, &mut back);
        for i in 0..4 {
            assert!((back[i] - q[i]).abs() < 1e-5, "{back:?} vs {q:?}");
        }
    }

    #[test]
    fn slerp_endpoints_and_shortest_path() {
        let a = [1.0, 0.0, 0.0, 0.0];
        let mut b = [0.0, 0.0, 0.0, 1.0];
        b[0] = -0.1;
        normalize(&mut b);
        let mut out = [0.0; 4];
        slerp(&a, &b, 0.0, &mut out);
        q_eq(&out, &a);
        slerp(&a, &b, 1.0, &mut out);
        // dot < 0 → 取 -b 的最短路径
        for (x, y) in out.iter().zip(b.iter()) {
            assert!((x + y).abs() < 1e-6, "{out:?} vs {b:?}");
        }
    }

    #[test]
    fn conjugate_transform_and_relative_and_angle_between() {
        let mut cal = [0.0; 4];
        from_axis_angle_vec(0.0, 0.2, 0.0, &mut cal);
        let mut meas = [0.0; 4];
        from_axis_angle_vec(0.1, 0.0, 0.0, &mut meas);
        let mut out = [0.0; 4];
        conjugate_transform(&cal, &meas, &mut out);
        assert!(
            (out[0] * out[0] + out[1] * out[1] + out[2] * out[2] + out[3] * out[3] - 1.0).abs()
                < 1e-5
        );
        let mut cal_inv = [0.0; 4];
        conjugate(&cal, &mut cal_inv);
        let out_copy = out;
        conjugate_transform(&cal_inv, &out_copy, &mut out);
        for (x, y) in out.iter().zip(meas.iter()) {
            assert!((x - y).abs() < 1e-5, "{out:?} vs {meas:?}");
        }
        let mut id = [0.0; 4];
        identity(&mut id);
        assert!(angle_between(&id, &id).abs() < 1e-6);
        assert!((angle_between(&id, &meas) - 0.1).abs() < 1e-4);
    }

    #[test]
    fn clamp_bounds_and_nan() {
        assert_eq!(clamp(-2.0, -1.0, 1.0), -1.0);
        assert_eq!(clamp(2.0, -1.0, 1.0), 1.0);
        assert_eq!(clamp(0.5, -1.0, 1.0), 0.5);
        assert!(clamp(f32::NAN, -1.0, 1.0).is_nan());
    }
}
