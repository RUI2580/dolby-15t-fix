//! 纯 std 音频数学原语（历史出处：原 `ac4_mix_rs` crate 的 `src/port.rs`，该 crate 已于 2H-7-12 删除）。
//!
//! 仅包含不依赖 `serde_json` / PyO3 的算法核心：Python 银行家舍入、
//! 12 通道半偶舍入量化与 i16 裁剪。保持 `forbid(unsafe_code)`。

#![forbid(unsafe_code)]

/// Python `round(float)` -> int：round half to even（银行家舍入）。
///
/// 与 Rust 内建 `f64::round()`（away-from-zero）在精确 .5 边界不同：
/// `0.5 -> 0`、`1.5 -> 2`、`-0.5 -> 0`、`-1.5 -> -2`、`2.5 -> 2`。
#[inline]
pub fn py_round(x: f64) -> i64 {
    let floor = x.floor();
    let frac = x - floor;
    let fl = floor as i64;
    if frac < 0.5 {
        fl
    } else if frac > 0.5 {
        fl + 1
    } else if fl & 1 == 0 {
        fl
    } else {
        fl + 1
    }
}

/// 量化 12 个累加器：半偶舍入并裁剪到 i16 范围，返回每通道值与裁剪计数。
///
/// 等价于 `port.rs::quantize_clip`。
#[inline]
pub fn quantize_clip(acc: &[f64; 12]) -> (Vec<i64>, i64) {
    let mut out = Vec::with_capacity(12);
    let mut clip_count: i64 = 0;
    for &a in acc {
        let mut v = py_round(a);
        if v > 32767 {
            v = 32767;
            clip_count += 1;
        } else if v < -32768 {
            v = -32768;
            clip_count += 1;
        }
        out.push(v);
    }
    (out, clip_count)
}

/// 与 [`quantize_clip`] 相同的半偶舍入与裁剪，但直接写入目标切片，
/// 不逐样本分配 `Vec<i64>`。等价于 `port.rs::quantize_clip_into`。
///
/// `dst` 至少需 12 个元素；超出部分由调用方保证。
#[inline]
pub fn quantize_clip_into(acc: &[f64; 12], dst: &mut [i16]) -> i64 {
    let mut clip_count: i64 = 0;
    for (i, &a) in acc.iter().enumerate() {
        let mut v = py_round(a);
        if v > 32767 {
            v = 32767;
            clip_count += 1;
        } else if v < -32768 {
            v = -32768;
            clip_count += 1;
        }
        dst[i] = v as i16;
    }
    clip_count
}

#[cfg(test)]
mod tests {
    use super::{py_round, quantize_clip, quantize_clip_into};

    #[test]
    fn py_round_half_to_even_boundaries() {
        // 精确 .5 边界：银行家舍入
        assert_eq!(py_round(0.5), 0); // 偶数 0
        assert_eq!(py_round(1.5), 2); // 偶数 2
        assert_eq!(py_round(2.5), 2); // 偶数 2
        assert_eq!(py_round(-0.5), 0); // 偶数 0
        assert_eq!(py_round(-1.5), -2); // 偶数 -2
        assert_eq!(py_round(-2.5), -2); // 偶数 -2
    }

    #[test]
    fn py_round_non_half_values() {
        assert_eq!(py_round(0.4), 0);
        assert_eq!(py_round(0.6), 1);
        assert_eq!(py_round(2.3), 2);
        assert_eq!(py_round(2.7), 3);
        assert_eq!(py_round(-1.4), -1);
        assert_eq!(py_round(-1.6), -2);
        assert_eq!(py_round(0.0), 0);
        assert_eq!(py_round(-0.0), 0);
        assert_eq!(py_round(3.0), 3);
    }

    #[test]
    fn quantize_clip_i16_bounds_and_count() {
        // 全部在范围内，无裁剪
        let acc = [
            0.0, 100.0, -100.0, 1.5, -1.5, 2.5, -2.5, 3.4, -3.6, 0.5, -0.5, 7.0,
        ];
        let (out, clip) = quantize_clip(&acc);
        assert_eq!(clip, 0);
        assert_eq!(out, vec![0, 100, -100, 2, -2, 2, -2, 3, -4, 0, 0, 7]);

        // 上界 32767 裁剪
        let acc_hi = [
            32767.6, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        ];
        let (out_hi, clip_hi) = quantize_clip(&acc_hi);
        assert_eq!(clip_hi, 1);
        assert_eq!(out_hi[0], 32767);

        // 下界 -32768 裁剪
        let acc_lo = [
            -32768.6, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        ];
        let (out_lo, clip_lo) = quantize_clip(&acc_lo);
        assert_eq!(clip_lo, 1);
        assert_eq!(out_lo[0], -32768);

        // 上下界同时裁剪
        let acc_both = [
            32768.0, -32769.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        ];
        let (out_both, clip_both) = quantize_clip(&acc_both);
        assert_eq!(clip_both, 2);
        assert_eq!(out_both[0], 32767);
        assert_eq!(out_both[1], -32768);
    }

    #[test]
    fn quantize_clip_into_writes_12_channels() {
        let acc = [
            0.5, 1.5, -0.5, -1.5, 2.5, -2.5, 100.0, -100.0, 32768.0, -32769.0, 3.4, -3.6,
        ];
        let mut dst = [0i16; 12];
        let clip = quantize_clip_into(&acc, &mut dst);
        // 上界与下界各裁剪 1 次
        assert_eq!(clip, 2);
        assert_eq!(dst, [0, 2, 0, -2, 2, -2, 100, -100, 32767, -32768, 3, -4]);
    }

    #[test]
    fn quantize_clip_and_into_agree() {
        // `quantize_clip_into` 与 `quantize_clip` 在相同输入上等价
        let acc = [
            1.5, -1.5, 0.5, -0.5, 32767.0, -32768.0, 32768.0, -32769.0, 2.5, -2.5, 7.7, -7.7,
        ];
        let (vec_out, vec_clip) = quantize_clip(&acc);
        let mut dst = [0i16; 12];
        let into_clip = quantize_clip_into(&acc, &mut dst);
        assert_eq!(vec_clip, into_clip);
        let expected: Vec<i16> = vec_out.iter().map(|v| *v as i16).collect();
        assert_eq!(dst.to_vec(), expected);
    }
}
