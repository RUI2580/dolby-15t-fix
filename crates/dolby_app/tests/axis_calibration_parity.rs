//! 阶段 2H-7-6：AxisCalibration（Java）→ `dolby_app::axis_calibration`（Rust）逐位对拍。
//!
//! 黄金用例由 `tools/gen_axis_calibration_fixture.java` 驱动 Java 源生成，
//! 期望值全部是 Java 端的 `Float.floatToIntBits` / `Double.doubleToLongBits` 十六进制，
//! 因此 NaN 归一为 canonical `7fc00000` / `7ff8000000000000`，`±0.0` 保留符号位。

use dolby_app::axis_calibration::{
    AxisAccumulator, CalibrationResult, ERR_HANDEDNESS, ERR_OK, ERR_YAW_TOO_SMALL, MIN_PITCH_DEG,
    MIN_ROLL_DEG, MIN_YAW_DEG, Session, TARGET_PITCH_DEG, TARGET_ROLL_DEG, TARGET_YAW_DEG, decode,
    encode, jacobi3x3, solve,
};
use dolby_app::quat_math;
use std::collections::BTreeMap;

const GOLDEN: &str = include_str!("data/axis_calibration_golden.tsv");

fn fx(v: f32) -> String {
    if v.is_nan() {
        "7fc00000".to_string()
    } else {
        format!("{:08x}", v.to_bits())
    }
}

fn dx(v: f64) -> String {
    if v.is_nan() {
        "7ff8000000000000".to_string()
    } else {
        format!("{:016x}", v.to_bits())
    }
}

fn fb(s: &str) -> f32 {
    f32::from_bits(u32::from_str_radix(s, 16).unwrap())
}

fn db(s: &str) -> f64 {
    f64::from_bits(u64::from_str_radix(s, 16).unwrap())
}

fn fmt_res(r: Option<&CalibrationResult>) -> String {
    match r {
        None => "null".to_string(),
        Some(r) => format!(
            "{},{},{},{},{},{},{},{},{},{},{}",
            r.error,
            fx(r.q_cal[0]),
            fx(r.q_cal[1]),
            fx(r.q_cal[2]),
            fx(r.q_cal[3]),
            fx(r.correction_deg),
            fx(r.ortho_deg),
            fx(r.residual_deg),
            fx(r.yaw_span_deg),
            fx(r.pitch_span_deg),
            fx(r.roll_span_deg)
        ),
    }
}

fn replay_into(acc: &mut AxisAccumulator, ops: &str) {
    for tok in ops.split(';').filter(|t| !t.is_empty()) {
        let p: Vec<&str> = tok.split(',').collect();
        match p[0] {
            "p" => acc.add_rot_vec(fb(p[1]), fb(p[2]), fb(p[3]), false),
            "n" => acc.add_rot_vec(fb(p[1]), fb(p[2]), fb(p[3]), true),
            "lock" => {
                acc.lock_first_direction();
            }
            _ => panic!("bad acc op {tok}"),
        }
    }
}

fn replay(ops: &str) -> AxisAccumulator {
    let mut acc = AxisAccumulator::new();
    replay_into(&mut acc, ops);
    acc
}

fn run_acc(ops: &str) -> String {
    let mut acc = AxisAccumulator::new();
    let mut out: Vec<String> = Vec::new();
    for tok in ops.split(';').filter(|t| !t.is_empty()) {
        let p: Vec<&str> = tok.split(',').collect();
        let item = match p[0] {
            "p" => {
                acc.add_rot_vec(fb(p[1]), fb(p[2]), fb(p[3]), false);
                continue;
            }
            "n" => {
                acc.add_rot_vec(fb(p[1]), fb(p[2]), fb(p[3]), true);
                continue;
            }
            "lock" => {
                if acc.lock_first_direction() {
                    "1".to_string()
                } else {
                    "0".to_string()
                }
            }
            "fit" => {
                let mut axis = [0.0f32; 3];
                let lin = acc.fit_axis(&mut axis);
                format!(
                    "{},{},{},{}",
                    fx(lin),
                    fx(axis[0]),
                    fx(axis[1]),
                    fx(axis[2])
                )
            }
            _ => format!(
                "state:{},{},{},{},{},{},{}",
                acc.get_sample_count(),
                acc.get_pos_count(),
                acc.get_neg_count(),
                fx(acc.get_pos_peak_deg()),
                fx(acc.get_neg_peak_deg()),
                fx(acc.get_span_deg()),
                fx(acc.get_cur_angle_deg())
            ),
        };
        out.push(item);
    }
    out.join("|")
}

fn sess_summary(s: &Session) -> String {
    format!(
        "{},{},{},{},{},{},{}",
        s.get_stage(),
        if s.is_running() { 1 } else { 0 },
        if s.can_advance_manually() { 1 } else { 0 },
        fx(s.get_step_peak_deg()),
        fx(s.get_step_target_deg()),
        fx(s.get_step_progress()),
        match s.result() {
            None => "null".to_string(),
            Some(r) => format!("res:{}", fmt_res(Some(r))),
        }
    )
}

fn run_session(events: &str) -> String {
    let mut s = Session::new();
    let mut out: Vec<String> = Vec::new();
    for ev in events.split(';').filter(|t| !t.is_empty()) {
        let p: Vec<&str> = ev.split(',').collect();
        let item = match p[0] {
            "s" => {
                s.start(p[1].parse::<i64>().unwrap());
                format!("s:{}", sess_summary(&s))
            }
            "c" => {
                s.cancel();
                format!("c:{}", sess_summary(&s))
            }
            "a" => {
                let r = s.advance_manually(p[1].parse::<i64>().unwrap());
                format!("aret:{}:{}", if r { 1 } else { 0 }, sess_summary(&s))
            }
            "q" => {
                let q = [fb(p[2]), fb(p[3]), fb(p[4]), fb(p[5])];
                let r = s.on_sample(&q, p[1].parse::<i64>().unwrap());
                format!("qret:{}:{}", if r { 1 } else { 0 }, sess_summary(&s))
            }
            _ => panic!("bad session event {ev}"),
        };
        out.push(item);
    }
    out.join("|")
}

/// 全量黄金对拍：157 行、7 类方法，逐位严格相等。
#[test]
fn axis_calibration_golden_parity() {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut failures: Vec<String> = Vec::new();
    let mut total = 0usize;

    for (lineno, line) in GOLDEN.lines().enumerate() {
        if line.is_empty() {
            continue;
        }
        total += 1;
        let cols: Vec<&str> = line.splitn(3, '\t').collect();
        assert_eq!(cols.len(), 3, "第 {} 行列数不是 3: {line:?}", lineno + 1);
        let (method, args, expected) = (cols[0], cols[1], cols[2]);
        *counts.entry(method).or_insert(0) += 1;

        let actual: String = match method {
            "consts" => {
                let errors = [ERR_OK, ERR_YAW_TOO_SMALL, 2, 3, 4, 5, 6, 7, ERR_HANDEDNESS];
                let targets = [TARGET_YAW_DEG, TARGET_PITCH_DEG, TARGET_ROLL_DEG];
                let mins = [MIN_YAW_DEG, MIN_PITCH_DEG, MIN_ROLL_DEG];
                let stages = [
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
                    Session::STAGE_ERROR,
                ];
                let join_i = |v: &[i32]| {
                    v.iter()
                        .map(|x| x.to_string())
                        .collect::<Vec<_>>()
                        .join(",")
                };
                let join_f = |v: &[f32]| v.iter().map(|x| fx(*x)).collect::<Vec<_>>().join(",");
                format!(
                    "{};{};{};{}",
                    join_i(&errors),
                    join_f(&targets),
                    join_f(&mins),
                    join_i(&stages)
                )
            }
            "jacobi" => {
                let v: Vec<f64> = args.split(',').map(db).collect();
                assert_eq!(v.len(), 6, "jacobi 输入应为 6 个 double: {args}");
                let mut vals = [0.0f64; 3];
                let mut vecs = [0.0f64; 9];
                jacobi3x3(v[0], v[1], v[2], v[3], v[4], v[5], &mut vals, &mut vecs);
                let a = vals.iter().map(|x| dx(*x)).collect::<Vec<_>>().join(",");
                let b = vecs.iter().map(|x| dx(*x)).collect::<Vec<_>>().join(",");
                format!("{a};{b}")
            }
            "acc" => run_acc(args),
            "solve" => {
                let parts: Vec<&str> = args.split("||").collect();
                assert_eq!(parts.len(), 3, "solve 需要三组累积器 ops");
                let (y, p, r) = (replay(parts[0]), replay(parts[1]), replay(parts[2]));
                fmt_res(Some(&solve(&y, &p, &r)))
            }
            "encode" => {
                if args == "NULL" {
                    encode(None)
                } else {
                    let p: Vec<&str> = args.split(',').collect();
                    let error: i32 = p[0].parse().unwrap();
                    // 生成器只拷贝前 qlen 个分量，其余分量保持 Java 数组初值 0.0。
                    let qlen: usize = p[1].parse().unwrap();
                    let mut q = [0.0f32; 4];
                    for (i, slot) in q.iter_mut().enumerate().take(qlen.min(4)) {
                        *slot = fb(p[2 + i]);
                    }
                    let ortho = fb(p[6]);
                    let residual = fb(p[7]);
                    let r = CalibrationResult::new(error, q, 0.0, ortho, residual, 0.0, 0.0, 0.0);
                    encode(Some(&r))
                }
            }
            "decode" => fmt_res(decode(Some(args)).as_ref()),
            "session" => run_session(args),
            other => panic!("未知方法 {other}（第 {} 行）", lineno + 1),
        };

        if actual != expected {
            failures.push(format!(
                "第 {} 行 [{method}] args={:?}\n  expected={}\n  actual  ={}",
                lineno + 1,
                &args[..args.len().min(90)],
                expected,
                actual
            ));
        }
    }

    assert!(
        failures.is_empty(),
        "{} / {total} 项不一致:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!(total, 157, "fixture 总行数");
    assert_eq!(counts.get("consts"), Some(&1));
    assert_eq!(counts.get("jacobi"), Some(&40));
    assert_eq!(counts.get("acc"), Some(&15));
    assert_eq!(counts.get("solve"), Some(&30));
    assert_eq!(counts.get("encode"), Some(&13));
    assert_eq!(counts.get("decode"), Some(&50));
    assert_eq!(counts.get("session"), Some(&8));
}

/// 结构断言：每行 jacobi 期望恰为 3 个特征值 + 9 个特征向量分量；
/// 每条 session 的事件数与返回项数一一对应；覆盖全部 11 个阶段与全部 9 个错误码。
#[test]
fn fixture_shape_and_coverage_assertions() {
    let mut jacobi_rows = 0usize;
    let mut stages_seen = [0usize; 11];
    let mut errors_seen = [0usize; 9];
    for line in GOLDEN.lines().filter(|l| !l.is_empty()) {
        let c: Vec<&str> = line.splitn(3, '\t').collect();
        match c[0] {
            "jacobi" => {
                jacobi_rows += 1;
                let (vals, vecs) = c[2].split_once(';').expect("jacobi 两段");
                assert_eq!(vals.split(',').count(), 3);
                assert_eq!(vecs.split(',').count(), 9);
                assert_eq!(c[1].split(',').count(), 6);
            }
            "acc" => {
                let ops = c[1].split(';').filter(|t| !t.is_empty()).count();
                let emitted = c[1]
                    .split(';')
                    .filter(|t| !t.is_empty() && !t.starts_with('p') && !t.starts_with('n'))
                    .count();
                assert_eq!(emitted, c[2].split('|').count());
                assert!(ops >= emitted);
            }
            "solve" => {
                assert_eq!(c[2].split(',').count(), 11, "solve 结果 11 字段");
                let err: usize = c[2].split(',').next().unwrap().parse().unwrap();
                errors_seen[err] += 1;
            }
            "session" => {
                let events = c[1].split(';').filter(|t| !t.is_empty()).count();
                let outs: Vec<&str> = c[2].split('|').collect();
                assert_eq!(events, outs.len(), "session 事件/返回数一一对应");
                for o in outs {
                    // qret/aret 的格式是 `前缀:布尔:摘要`，s/c 是 `前缀:摘要`。
                    let field = if o.starts_with("qret:") || o.starts_with("aret:") {
                        2
                    } else {
                        1
                    };
                    let stage: usize = o
                        .split(':')
                        .nth(field)
                        .unwrap()
                        .split(',')
                        .next()
                        .unwrap()
                        .parse()
                        .unwrap();
                    stages_seen[stage] += 1;
                }
            }
            _ => {}
        }
    }
    assert_eq!(jacobi_rows, 40);
    for (err, n) in errors_seen.iter().enumerate() {
        assert!(*n > 0, "solve 黄金未覆盖错误码 {err}");
    }
    for (stage, n) in stages_seen.iter().enumerate() {
        assert!(*n > 0, "session 黄金未覆盖阶段 {stage}");
    }
    // 自动成功路径必须真的到达 DONE，而不是停在中间。
    let first_session = GOLDEN
        .lines()
        .find(|l| l.starts_with("session\t"))
        .unwrap()
        .split('\t')
        .nth(2)
        .unwrap();
    let done = first_session.split('|').any(|o| o.starts_with("qret:1:9,"));
    assert!(done, "session 1 应自动推进到 STAGE_DONE");
}

struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0
    }
    fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn signed(&mut self) -> f64 {
        self.unit() * 2.0 - 1.0
    }
}

// ---------------------------------------------------------------- 属性测试（≥6）

/// 属性 1：Jacobi 保持迹，且每个特征对满足 A·v ≈ λ·v（随机对称阵 200 组）。
#[test]
fn prop_jacobi_trace_and_eigen_residual() {
    let mut rng = Rng(0x2026_1224_0000_0001);
    for case in 0..200 {
        let scale = [0.01f64, 1.0, 1000.0][case % 3];
        let a00 = rng.signed() * scale;
        let a11 = rng.signed() * scale;
        let a22 = rng.signed() * scale;
        let a01 = rng.signed() * scale;
        let a02 = rng.signed() * scale;
        let a12 = rng.signed() * scale;
        let mut vals = [0.0f64; 3];
        let mut vecs = [0.0f64; 9];
        jacobi3x3(a00, a01, a02, a11, a12, a22, &mut vals, &mut vecs);
        let a = [[a00, a01, a02], [a01, a11, a12], [a02, a12, a22]];
        let trace = a00 + a11 + a22;
        let sum = vals[0] + vals[1] + vals[2];
        assert!(
            (trace - sum).abs() <= 1e-9 * scale.max(1.0),
            "case {case}: trace {trace} vs sum {sum}"
        );
        for k in 0..3 {
            let v = [vecs[k * 3], vecs[k * 3 + 1], vecs[k * 3 + 2]];
            for i in 0..3 {
                let av = a[i][0] * v[0] + a[i][1] * v[1] + a[i][2] * v[2];
                assert!(
                    (av - vals[k] * v[i]).abs() <= 1e-8 * scale.max(1.0),
                    "case {case} eig {k} row {i}: av={av} lam*v={}",
                    vals[k] * v[i]
                );
            }
        }
    }
}

/// 属性 2：特征向量矩阵列正交归一（VᵀV = I）。
#[test]
fn prop_jacobi_eigenvectors_orthonormal() {
    let mut rng = Rng(0x2026_1224_0000_0002);
    for case in 0..200 {
        let s = [0.1f64, 1.0, 500.0][case % 3];
        let (a00, a11, a22) = (rng.signed() * s, rng.signed() * s, rng.signed() * s);
        let (a01, a02, a12) = (rng.signed() * s, rng.signed() * s, rng.signed() * s);
        let mut vals = [0.0f64; 3];
        let mut vecs = [0.0f64; 9];
        jacobi3x3(a00, a01, a02, a11, a12, a22, &mut vals, &mut vecs);
        for i in 0..3 {
            for j in 0..3 {
                let dot = (0..3)
                    .map(|r| vecs[i * 3 + r] * vecs[j * 3 + r])
                    .sum::<f64>();
                let expect = if i == j { 1.0 } else { 0.0 };
                assert!(
                    (dot - expect).abs() <= 1e-10,
                    "case {case}: col {i}·col {j} = {dot}"
                );
            }
        }
    }
}

/// 属性 3：任意单位四元数 encode→decode 往返后角度误差 < 1e-4，ortho/residual 保留到 2 位小数。
#[test]
fn prop_encode_decode_roundtrip_random_quaternions() {
    let mut rng = Rng(0x2026_1224_0000_0003);
    for case in 0..300 {
        let mut q = [
            rng.signed() as f32,
            rng.signed() as f32,
            rng.signed() as f32,
            rng.signed() as f32,
        ];
        let n = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
        if n < 1e-3 {
            continue;
        }
        for v in q.iter_mut() {
            *v /= n;
        }
        let ortho = 60.0 + rng.unit() as f32 * 60.0;
        let residual = rng.unit() as f32 * 5.0;
        let r = CalibrationResult::new(ERR_OK, q, 0.0, ortho, residual, 0.0, 0.0, 0.0);
        let enc = encode(Some(&r));
        let dec = decode(Some(&enc)).unwrap_or_else(|| panic!("case {case}: 往返解码失败 {enc:?}"));
        assert_eq!(dec.error, ERR_OK);
        let dot = q
            .iter()
            .zip(dec.q_cal.iter())
            .map(|(a, b)| a * b)
            .sum::<f32>();
        assert!(
            dot.abs() > 0.99999,
            "case {case}: 四元数角度漂移 dot={dot} enc={enc}"
        );
        assert!(
            (dec.ortho_deg - ortho).abs() <= 0.0051,
            "case {case}: ortho"
        );
        assert!(
            (dec.residual_deg - residual).abs() <= 0.0051,
            "case {case}: residual"
        );
        assert!(dec.correction_deg.is_finite() && (0.0..=180.0).contains(&dec.correction_deg));
    }
}

/// 属性 4：encode 拒绝 None / 非 OK 结果；decode 拒绝空串、短串、非数、非单位四元数与坏字段。
#[test]
fn prop_encode_decode_reject_invalid() {
    assert_eq!(encode(None), "");
    let q = [1.0f32, 0.0, 0.0, 0.0];
    for err in [1, 2, 3, 4, 5, 6, 7, 8, -1] {
        let r = CalibrationResult::new(err, q, 0.0, 90.0, 0.0, 0.0, 0.0, 0.0);
        assert_eq!(encode(Some(&r)), "", "error={err} 不应被持久化");
    }
    for bad in [
        "",
        " ",
        ",",
        "1,0,0",
        "NaN,0,0,0",
        "Infinity,0,0,0",
        "-Infinity,0,0,0",
        "0,0,0,0",
        "0.49999997,0.5,0,0",
        "0.86602545,0.86602545,0,0",
        "0.5,0.5,0.5,0.5,abc,1.0",
        "0.5,0.5,0.5,0.5,90.0,abc",
        "0.5,0.5,0.5,0.5, ,1.0",
        "1.0garbage,0,0,0",
        "1e40,0,0,0",
        "1e50,0,0,0",
    ] {
        assert!(decode(Some(bad)).is_none(), "decode({bad:?}) 应返回 None");
    }
    assert!(decode(None).is_none());
}

/// 属性 5：累积器峰值单调不减、样本计数自洽、span = posPeak + negPeak、当前角非负有限。
#[test]
fn prop_accumulator_monotonic_and_counters() {
    let mut rng = Rng(0x2026_1224_0000_0005);
    for trial in 0..40 {
        let mut acc = AxisAccumulator::new();
        let mut locked = false;
        let mut prev_pos = 0.0f32;
        let mut prev_neg = 0.0f32;
        for step in 0..80 {
            let amp = if step < 12 {
                0.02
            } else {
                0.25 + rng.unit() as f32 * 0.35
            };
            let (vx, vy, vz) = (
                rng.signed() as f32 * amp,
                rng.signed() as f32 * amp + if step % 2 == 0 { amp * 0.5 } else { -amp * 0.5 },
                rng.signed() as f32 * amp,
            );
            let negative = step >= 40;
            acc.add_rot_vec(vx, vy, vz, negative);
            if step == 39 {
                locked = acc.lock_first_direction();
            }
            let pp = acc.get_pos_peak_deg();
            let np = acc.get_neg_peak_deg();
            assert!(
                pp >= prev_pos || pp == prev_pos,
                "trial {trial} step {step}: posPeak 回退"
            );
            assert!(
                np >= prev_neg || np == prev_neg,
                "trial {trial} step {step}: negPeak 回退"
            );
            prev_pos = pp;
            prev_neg = np;
            let sc = acc.get_sample_count();
            let pc = acc.get_pos_count();
            let nc = acc.get_neg_count();
            assert!(sc >= 0 && pc >= 0 && nc >= 0);
            assert!(
                pc <= sc && nc <= sc,
                "trial {trial}: pos {pc} neg {nc} sample {sc}"
            );
            assert_eq!(
                acc.get_span_deg().to_bits(),
                (pp + np).to_bits(),
                "span 应为峰值之和"
            );
            let cur = acc.get_cur_angle_deg();
            assert!(cur.is_finite() && cur >= 0.0, "cur={cur}");
            if !locked {
                assert_eq!(nc, 0, "未锁定方向前负半程投影应为 0");
            }
        }
        let mut axis = [0.0f32; 3];
        let lin = acc.fit_axis(&mut axis);
        assert!(
            lin.is_finite() && (0.0..=1.0).contains(&lin),
            "trial {trial}: lin={lin}"
        );
        if lin > 0.0 {
            let len = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
            assert!(
                (len - 1.0).abs() < 1e-3,
                "trial {trial}: 拟合轴应单位化 len={len}"
            );
        }
    }
}

fn perfect_acc(axis: [f32; 3]) -> AxisAccumulator {
    let mut acc = AxisAccumulator::new();
    let degs = [5.0f32, 10.0, 15.0, 20.0, 26.0, 30.0];
    for d in degs {
        let r = d.to_radians();
        acc.add_rot_vec(axis[0] * r, axis[1] * r, axis[2] * r, false);
    }
    assert!(acc.lock_first_direction());
    for d in degs {
        let r = d.to_radians();
        acc.add_rot_vec(-axis[0] * r, -axis[1] * r, -axis[2] * r, true);
    }
    acc
}

/// 属性 6：对任意轻度倾斜的三轴（右手系、两两近似正交）求解应得 ERR_OK，且 qCal 单位化、
/// 角度/残差/摆幅均有限非负，orthoDeg 落在 [60,120]。
#[test]
fn prop_solve_tilted_axes_ok_and_unit_quaternion() {
    let mut rng = Rng(0x2026_1224_0000_0006);
    for case in 0..80 {
        let t = 0.12f32;
        let yaw = [rng.signed() as f32 * t, 1.0, rng.signed() as f32 * t];
        let pitch = [-1.0, rng.signed() as f32 * t, rng.signed() as f32 * t];
        let roll = [rng.signed() as f32 * t, rng.signed() as f32 * t, 1.0];
        let r = solve(&perfect_acc(yaw), &perfect_acc(pitch), &perfect_acc(roll));
        assert_eq!(
            r.error, ERR_OK,
            "case {case}: 期望成功，ortho={} q={:?}",
            r.ortho_deg, r.q_cal
        );
        let norm = r.q_cal.iter().map(|v| v * v).sum::<f32>().sqrt();
        assert!((norm - 1.0).abs() < 1e-4, "case {case}: |qCal|={norm}");
        assert!(
            r.ortho_deg >= 60.0 && r.ortho_deg <= 120.0,
            "case {case}: ortho={}",
            r.ortho_deg
        );
        for v in [
            r.correction_deg,
            r.ortho_deg,
            r.residual_deg,
            r.yaw_span_deg,
            r.pitch_span_deg,
            r.roll_span_deg,
        ] {
            assert!(v.is_finite() && v >= 0.0, "case {case}: 非有限/负值 {v}");
        }
        assert!(
            r.correction_deg < 45.0,
            "case {case}: 轻倾斜修正角过大 {}",
            r.correction_deg
        );
        assert!(r.is_ok());
    }
}

fn auto_success_events() -> String {
    GOLDEN
        .lines()
        .find(|l| l.starts_with("session\t"))
        .unwrap()
        .split('\t')
        .nth(1)
        .unwrap()
        .to_string()
}

/// 属性 7：到达 STAGE_DONE 后继续喂样本或手动推进都应返回 false 且状态不变；cancel 回到 IDLE 并清空结果。
#[test]
fn prop_session_done_is_terminal_and_cancel_clears() {
    let events = auto_success_events();
    let mut s = Session::new();
    for ev in events.split(';').filter(|t| !t.is_empty()) {
        let p: Vec<&str> = ev.split(',').collect();
        match p[0] {
            "s" => s.start(p[1].parse::<i64>().unwrap()),
            "c" => s.cancel(),
            "a" => {
                s.advance_manually(p[1].parse::<i64>().unwrap());
            }
            "q" => {
                let q = [fb(p[2]), fb(p[3]), fb(p[4]), fb(p[5])];
                s.on_sample(&q, p[1].parse::<i64>().unwrap());
            }
            _ => unreachable!(),
        }
        if s.get_stage() == Session::STAGE_DONE {
            break;
        }
    }
    assert_eq!(s.get_stage(), Session::STAGE_DONE, "自动路径应到达 DONE");
    assert!(!s.is_running());
    assert!(!s.can_advance_manually());
    let r = s.result().cloned().expect("DONE 应有结果");
    assert!(r.is_ok());
    assert_eq!(r.error, ERR_OK);
    let stage_before = s.get_stage();
    let result_before = fmt_res(s.result());
    for (i, t) in [7000i64, 8000, 9000, 12000].iter().enumerate() {
        let mut q = [1.0f32, 0.0, 0.0, 0.0];
        q[1 + i % 3] = 0.01 * (i as f32 + 1.0);
        assert!(!s.on_sample(&q, *t), "DONE 后 on_sample 应返回 false");
        assert!(
            !s.advance_manually(*t),
            "DONE 后 advance_manually 应返回 false"
        );
        assert_eq!(s.get_stage(), stage_before);
        assert_eq!(fmt_res(s.result()), result_before, "DONE 后结果不应改变");
    }
    s.cancel();
    assert_eq!(s.get_stage(), Session::STAGE_IDLE);
    assert!(!s.is_running());
    // Java cancel() 只清运行状态，不清 result（结果保持到下一次 start）。
    assert_eq!(fmt_res(s.result()), result_before, "cancel 不应改动结果");
    assert!(!s.advance_manually(20000));
    assert!(!s.on_sample(&[1.0, 0.0, 0.0, 0.0], 20001));
    assert_eq!(s.get_stage(), Session::STAGE_IDLE);
}

/// 属性 8：以固定随机种子生成「完美三轴」样本，逐步喂给 Session 时偏航/俯仰/滚转阶段
/// 严格按 1→2→3→4→5→6→7→8→9 推进，且中途每个阶段的 peak 都不超过该阶段 target 的 1.2 倍。
#[test]
fn prop_session_stage_order_and_peak_bounds() {
    let q_axis = |ax: f32, ay: f32, az: f32, deg: f32| -> [f32; 4] {
        let r = deg.to_radians();
        let mut q = [0.0f32; 4];
        quat_math::from_axis_angle_vec(ax * r, ay * r, az * r, &mut q);
        q
    };
    let ident = [1.0f32, 0.0, 0.0, 0.0];
    let mut s = Session::new();
    s.start(0);
    let mut t = 300i64;
    assert!(!s.on_sample(&ident, t));
    assert_eq!(s.get_stage(), Session::STAGE_YAW_POS);
    let mut observed = vec![s.get_stage()];
    let plan: [(i32, f32, f32, f32, f32); 3] = [
        (Session::STAGE_YAW_POS, 0.0, 1.0, 0.0, TARGET_YAW_DEG),
        (Session::STAGE_PITCH_POS, -1.0, 0.0, 0.0, TARGET_PITCH_DEG),
        (Session::STAGE_ROLL_POS, 0.0, 0.0, 1.0, TARGET_ROLL_DEG),
    ];
    for (stage, ax, ay, az, target) in plan {
        assert_eq!(s.get_stage(), stage, "应进入正半程阶段 {stage}");
        for d in [5.0f32, 10.0, 15.0, target, target + 2.0] {
            t += 50;
            let q = q_axis(ax, ay, az, d);
            s.on_sample(&q, t);
            let peak = s.get_step_peak_deg();
            assert!(
                peak <= target * 1.2,
                "stage {stage}: peak {peak} 超过 target {target} 的 1.2 倍"
            );
            if observed.last() != Some(&s.get_stage()) {
                observed.push(s.get_stage());
            }
        }
        // 负半程：同一阶段内继续，方向反转（负角度对应正向轴的反向旋转）。
        let neg_stage = stage + 1;
        for d in [5.0f32, 10.0, 15.0, target, target + 2.0] {
            t += 50;
            let q = q_axis(ax, ay, az, -d);
            s.on_sample(&q, t);
            let peak = s.get_step_peak_deg();
            assert!(
                peak <= target * 1.2,
                "stage {neg_stage}: peak {peak} 超过 target {target} 的 1.2 倍"
            );
            if observed.last() != Some(&s.get_stage()) {
                observed.push(s.get_stage());
            }
        }
        // 回中：静止在中位足够久（先等负半程 200ms 到位保持，再满足 380ms 近中位静止），自动进入下一轴或 DONE。
        for _ in 0..24 {
            t += 50;
            s.on_sample(&ident, t);
            if observed.last() != Some(&s.get_stage()) {
                observed.push(s.get_stage());
            }
        }
    }
    assert_eq!(s.get_stage(), Session::STAGE_DONE, "三轴完成后应 DONE");
    assert_eq!(
        observed,
        vec![1, 2, 3, 4, 5, 6, 7, 8, 9],
        "阶段应严格按序推进"
    );
    let r = s.result().unwrap();
    assert_eq!(r.error, ERR_OK);
    assert!((r.yaw_span_deg - (TARGET_YAW_DEG + 2.0) * 2.0).abs() < 0.01);
}
