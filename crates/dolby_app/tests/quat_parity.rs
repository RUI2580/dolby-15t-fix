//! 与 `QuatMath.java` 黄金 fixture 逐位对拍（Float.floatToIntBits 语义，NaN 规范化）。
//! fixture 由 `tools/gen_quat_fixture.java` 生成，覆盖全部 17 个 public static 方法。

use dolby_app::quat_math;

fn parse_bits(s: &str) -> f32 {
    let bits = u32::from_str_radix(s.trim(), 16).expect("invalid hex f32 bits");
    f32::from_bits(bits)
}

fn canonical(v: f32) -> u32 {
    if v.is_nan() {
        f32::NAN.to_bits()
    } else {
        v.to_bits()
    }
}

fn parse_args(s: &str) -> Vec<Vec<f32>> {
    s.split(';')
        .map(|seg| seg.split(',').map(parse_bits).collect())
        .collect()
}

fn parse_expected(s: &str) -> Vec<u32> {
    s.split(',')
        .map(|tok| u32::from_str_radix(tok.trim(), 16).expect("invalid expected hex bits"))
        .collect()
}

fn check_bits(label: &str, actual: &[f32], expected: &[u32]) -> Result<(), String> {
    if actual.len() != expected.len() {
        return Err(format!(
            "{label}: len {} vs {}",
            actual.len(),
            expected.len()
        ));
    }
    for (i, (a, e)) in actual.iter().zip(expected.iter()).enumerate() {
        let ab = canonical(*a);
        let eb =
            if *e == 0x7fc0_0000 || (*e & 0x7f80_0000) == 0x7f80_0000 && (*e & 0x007f_ffff) != 0 {
                f32::NAN.to_bits()
            } else {
                *e
            };
        if ab != eb {
            return Err(format!(
                "{label}[{i}]: got {a} ({ab:08x}), expected {eb:08x}",
            ));
        }
    }
    Ok(())
}

fn run_case(method: &str, args: &[Vec<f32>], expected: &[u32]) -> Result<(), String> {
    match method {
        "identity" => {
            let mut q = args[0].clone();
            quat_math::identity(&mut q);
            check_bits(method, &q, expected)
        }
        "normalize" => {
            let mut q = args[0].clone();
            quat_math::normalize(&mut q);
            check_bits(method, &q, expected)
        }
        "conjugate" => {
            let mut out = [0.0f32; 4];
            quat_math::conjugate(&args[0], &mut out);
            check_bits(method, &out, expected)
        }
        "fromHeadTrackerVec" => {
            let mut out = [0.0f32; 4];
            quat_math::from_head_tracker_vec(args[0][0], args[0][1], args[0][2], &mut out);
            check_bits(method, &out, expected)
        }
        "toHeadTrackerVec" => {
            let mut out = [0.0f32; 3];
            quat_math::to_head_tracker_vec(&args[0], &mut out);
            check_bits(method, &out, expected)
        }
        "fromAxisAngleVec" => {
            let mut out = [0.0f32; 4];
            quat_math::from_axis_angle_vec(args[0][0], args[0][1], args[0][2], &mut out);
            check_bits(method, &out, expected)
        }
        "toAxisAngleVec" => {
            let mut out = [0.0f32; 3];
            quat_math::to_axis_angle_vec(&args[0], &mut out);
            check_bits(method, &out, expected)
        }
        "conjugateTransform" => {
            let mut out = [0.0f32; 4];
            quat_math::conjugate_transform(&args[0], &args[1], &mut out);
            check_bits(method, &out, expected)
        }
        "fromEulerDeg" => {
            let mut out = [0.0f32; 4];
            quat_math::from_euler_deg(args[0][0], args[0][1], args[0][2], &mut out);
            check_bits(method, &out, expected)
        }
        "multiply" => {
            let mut out = [0.0f32; 4];
            quat_math::multiply(&args[0], &args[1], &mut out);
            check_bits(method, &out, expected)
        }
        "relative" => {
            let mut out = [0.0f32; 4];
            quat_math::relative(&args[0], &args[1], &mut out);
            check_bits(method, &out, expected)
        }
        "slerp" => {
            let mut out = [0.0f32; 4];
            quat_math::slerp(&args[0], &args[1], args[2][0], &mut out);
            check_bits(method, &out, expected)
        }
        "fromMatrix3" => {
            let mut out = [0.0f32; 4];
            quat_math::from_matrix3(&args[0], &mut out);
            check_bits(method, &out, expected)
        }
        "toMatrix3" => {
            let mut out = [0.0f32; 9];
            quat_math::to_matrix3(&args[0], &mut out);
            check_bits(method, &out, expected)
        }
        "toEulerDeg" => {
            let mut out = [0.0f32; 3];
            quat_math::to_euler_deg(&args[0], &mut out);
            check_bits(method, &out, expected)
        }
        "angleBetween" => {
            let v = quat_math::angle_between(&args[0], &args[1]);
            check_bits(method, &[v], expected)
        }
        "clamp" => {
            let v = quat_math::clamp(args[0][0], args[0][1], args[0][2]);
            check_bits(method, &[v], expected)
        }
        other => Err(format!("unknown method: {other}")),
    }
}

#[test]
fn quat_math_matches_java_golden_fixture_bit_exact() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/quat_golden.tsv");
    let content = std::fs::read_to_string(path).expect("read quat_golden.tsv");
    let mut cases = 0usize;
    let mut first_failure: Option<String> = None;
    for (idx, line) in content.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 3, "line {}: expected 3 TSV columns", idx + 1);
        let args = parse_args(cols[1]);
        let expected = parse_expected(cols[2]);
        if let Err(err) = run_case(cols[0], &args, &expected) {
            if first_failure.is_none() {
                first_failure = Some(format!(
                    "line {} ({}): {err} | input={}",
                    idx + 1,
                    cols[0],
                    cols[1]
                ));
            }
        }
        cases += 1;
    }
    assert!(cases >= 1000, "fixture too small: {cases}");
    if let Some(err) = first_failure {
        panic!("quat parity mismatch: {err}");
    }
}
