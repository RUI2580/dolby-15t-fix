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
}
