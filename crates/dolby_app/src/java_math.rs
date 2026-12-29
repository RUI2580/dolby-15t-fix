//! Java 数学语义辅助函数集中模块（不修改 quat_math.rs 现有公开 API）。

pub(crate) use crate::quat_math::{clamp, java_max_f32};

/// Java Math.min(double, double)：任一 NaN 返回 NaN，-0.0 < +0.0。
pub fn java_min_f64(a: f64, b: f64) -> f64 {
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
            a
        }
    } else {
        a
    }
}

/// Java Math.max(double, double)：任一 NaN 返回 NaN。
pub fn java_max_f64(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a > b {
        a
    } else if a < b {
        b
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_positive() || b.is_sign_positive() {
            0.0
        } else {
            a
        }
    } else {
        a
    }
}

/// Java Math.round(float) -> int：floor(x + 0.5)，饱和到 i32::MIN/MAX。
pub fn java_round_f32(v: f32) -> i32 {
    if v.is_nan() {
        0
    } else {
        let d = (v as f64 + 0.5).floor();
        if d <= i32::MIN as f64 {
            i32::MIN
        } else if d >= i32::MAX as f64 {
            i32::MAX
        } else {
            d as i32
        }
    }
}

/// Java Math.round(double) -> long：floor(x + 0.5)，饱和到 i64::MIN/MAX。
pub fn java_round_f64(v: f64) -> i64 {
    if v.is_nan() {
        0
    } else {
        let d = (v + 0.5).floor();
        if d <= i64::MIN as f64 {
            i64::MIN
        } else if d >= i64::MAX as f64 {
            i64::MAX
        } else {
            d as i64
        }
    }
}

/// Java `(float) Math.sqrt(double)`：f64 中间计算再 cast f32。
pub fn java_sqrt_f32(v: f32) -> f32 {
    (v as f64).sqrt() as f32
}

/// Java `(float) Math.toRadians(double)`：`deg / 180.0 * PI` 后 cast f32。
pub const fn java_to_radians_f32(deg: f32) -> f32 {
    (deg as f64 / 180.0 * std::f64::consts::PI) as f32
}

/// Java `Math.toDegrees(double)`：`rad * 180.0 / PI`（f64 中间计算）。
pub fn java_to_degrees_f64(rad: f64) -> f64 {
    rad * 180.0 / std::f64::consts::PI
}

/// Java `(float) Math.toDegrees(double)`。
pub fn java_to_degrees_f32(rad: f64) -> f32 {
    java_to_degrees_f64(rad) as f32
}

/// Java `String.trim()`：仅裁掉 <= U+0020 的字符（不同于 Rust `str::trim` 的 Unicode 空白）。
pub fn java_trim(s: &str) -> &str {
    s.trim_matches(|c: char| c <= '\u{0020}')
}

/// Java `String.format(Locale.ROOT, "%.2f", v)`：
/// Java Formatter 用 `new BigDecimal(Double.toString(v))` + HALF_UP，
/// 即按 Double.toString 的最短十进制表示舍入，而非 IEEE754 二进制精确值。
/// 与 Rust 原生 `{:.2}`（ties-to-even）在 .5 边界不同。
pub fn java_format_f64_2_half_up(v: f64) -> String {
    if v.is_nan() {
        return "NaN".to_string();
    }
    if v.is_infinite() {
        return if v.is_sign_negative() {
            "-Infinity"
        } else {
            "Infinity"
        }
        .to_string();
    }
    let neg = v.is_sign_negative();
    // Rust Display 输出最短往返十进制，与 JDK 17 Double.toString 在这些值上一致。
    let s = format!("{}", v.abs());
    if s.contains(['e', 'E']) {
        return format!("{}{:.2}", if neg { "-" } else { "" }, v.abs());
    }
    let (int_part, frac_part) = match s.split_once('.') {
        Some((i, f)) => (i, f),
        None => (s.as_str(), ""),
    };
    let mut cents: u128 = int_part.parse().unwrap_or(0) * 100;
    let mut d = frac_part.as_bytes().to_vec();
    while d.len() < 3 {
        d.push(b'0');
    }
    cents += (d[0] - b'0') as u128 * 10 + (d[1] - b'0') as u128;
    if d[2] >= b'5' {
        cents += 1;
    }
    format!(
        "{}{}.{:02}",
        if neg { "-" } else { "" },
        cents / 100,
        cents % 100
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn min_max_nan_and_signed_zero() {
        assert!(java_min_f64(f64::NAN, 1.0).is_nan());
        assert!(java_max_f64(1.0, f64::NAN).is_nan());
        assert_eq!(java_min_f64(-0.0, 0.0).to_bits(), (-0.0f64).to_bits());
        assert_eq!(java_max_f64(-0.0, 0.0).to_bits(), (0.0f64).to_bits());
        assert_eq!(java_min_f64(3.0, 5.0), 3.0);
        assert_eq!(java_max_f64(3.0, 5.0), 5.0);
    }

    #[test]
    fn round_saturation_and_nan() {
        assert_eq!(java_round_f32(f32::NAN), 0);
        assert_eq!(java_round_f32(2.5), 3);
        assert_eq!(java_round_f32(-2.5), -2);
        assert_eq!(java_round_f32(f32::MAX), i32::MAX);
        assert_eq!(java_round_f64(f64::NAN), 0);
        assert_eq!(java_round_f64(2.5), 3);
        assert_eq!(java_round_f64(-2.5), -2);
        assert_eq!(java_round_f64(f64::MAX), i64::MAX);
    }

    #[test]
    fn radians_and_degrees_match_java_order() {
        // Java 17 实测：(float) Math.toRadians(4.5) == 0x3da0d97c
        assert_eq!(java_to_radians_f32(4.5).to_bits(), 0x3da0_d97c);
        // Java 17 实测：(float) Math.toDegrees(0.5) == 0x41e52ee1
        assert_eq!(java_to_degrees_f32(0.5).to_bits(), 0x41e5_2ee1);
        assert_eq!(java_to_degrees_f64(std::f64::consts::PI), 180.0);
    }

    #[test]
    fn format_f64_2_half_up_matches_java_formatter() {
        // Java 17 String.format(Locale.ROOT, "%.2f", v) 实测值（HALF_UP，非 ties-to-even）
        assert_eq!(java_format_f64_2_half_up(0.125), "0.13");
        assert_eq!(java_format_f64_2_half_up(-0.125), "-0.13");
        assert_eq!(java_format_f64_2_half_up(44.05), "44.05");
        assert_eq!(java_format_f64_2_half_up(96.005), "96.01");
        assert_eq!(java_format_f64_2_half_up(2.675), "2.68");
        assert_eq!(java_format_f64_2_half_up(-2.675), "-2.68");
        assert_eq!(java_format_f64_2_half_up(0.0), "0.00");
        assert_eq!(java_format_f64_2_half_up(f64::NAN), "NaN");
        assert_eq!(java_format_f64_2_half_up(f64::INFINITY), "Infinity");
        assert_eq!(java_format_f64_2_half_up(f64::NEG_INFINITY), "-Infinity");
    }
}
