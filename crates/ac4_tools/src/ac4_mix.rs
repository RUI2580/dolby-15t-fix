//! AC-4 段混音快速内核（阶段 2B-2）。
//!
//! 等价移植自 `rust_bridge/rust/ac4_mix_rs/src/port.rs` 的零拷贝流式内核：
//! `FastRoute` / `FastObj` / `FastSegment` 类型与
//! `mix_static_fast` / `mix_ramp_fast` / `render_segments_fast` 三个函数。
//!
//! 量化与舍入不在此复制实现，统一调用 `dolby_common::math::quantize_clip_into`
//! （半偶舍入 + i16 裁剪），保持单一事实来源。原 `port.rs` 不作修改。
//!
//! 依赖 `serde_json::Value` 的函数（`mix_static_segment` / `mix_ramp_segment` /
//! `prepared` 系列 / `render_all` / `parse_routes` / `parse_objs`）本阶段不迁移。

use dolby_common::math::quantize_clip_into;

/// 静态路由项：`(输入通道偏移, 输出通道索引, 增益)`。
pub type FastRoute = (usize, usize, f64);

/// 斜坡对象：`(输入通道偏移, 上一增益向量, 目标增益向量)`。
pub type FastObj = (usize, Vec<f64>, Vec<f64>);

/// 单个混音段：`(start, end, kind, routes, objs, ramp_dur)`。
/// `kind == 0` 为静态段，否则为斜坡段。
pub type FastSegment = (i64, i64, i64, Vec<FastRoute>, Vec<FastObj>, i64);

/// 静态混音：直接从 `dst` 的 `start` 样本偏移处写入结果，返回裁剪计数。
pub fn mix_static_fast(
    pcm_in: &[i64],
    in_ch: i64,
    routes: &[FastRoute],
    start: i64,
    end: i64,
    dst: &mut [i16],
) -> Result<i64, String> {
    if start >= end {
        return Ok(0);
    }
    let base = (start as usize).saturating_mul(12);
    let mut clip_count: i64 = 0;
    let mut s = start;
    let mut o = 0usize;
    while s < end {
        let in_base = s.wrapping_mul(in_ch) as usize;
        let mut acc = [0.0f64; 12];
        for &(oi, k, g) in routes {
            let idx = in_base.wrapping_add(oi);
            let xv = *pcm_in
                .get(idx)
                .ok_or_else(|| format!("IndexError: index {idx} out of range"))?;
            if k < 12 {
                acc[k] += (xv as f64) * g;
            }
        }
        let lo = base.saturating_add(o.saturating_mul(12));
        let hi = lo.saturating_add(12);
        let slot = dst
            .get_mut(lo..hi)
            .ok_or_else(|| format!("IndexError: output index {lo} out of range"))?;
        clip_count += quantize_clip_into(&acc, slot);
        s += 1;
        o += 1;
    }
    Ok(clip_count)
}

/// 斜坡混音：`ramp_dur == 0` 先报错（与 Python 源一致），再判断区间。
pub fn mix_ramp_fast(
    pcm_in: &[i64],
    in_ch: i64,
    active_objs: &[FastObj],
    start: i64,
    end: i64,
    ramp_dur: i64,
    dst: &mut [i16],
) -> Result<i64, String> {
    if ramp_dur == 0 {
        return Err("ZeroDivisionError: float division by zero".into());
    }
    if start >= end {
        return Ok(0);
    }
    let inv_ramp = 1.0f64 / (ramp_dur as f64);
    let base = (start as usize).saturating_mul(12);
    let mut clip_count: i64 = 0;
    let mut idx_seg = 0i64;
    let mut s = start;
    let mut o = 0usize;
    while s < end {
        let alpha = 1.0f64.min(((idx_seg + 1) as f64) * inv_ramp);
        let one_m = 1.0 - alpha;
        let in_base = s.wrapping_mul(in_ch) as usize;
        let mut acc = [0.0f64; 12];
        for (oi, pg, tg) in active_objs {
            let idx = in_base.wrapping_add(*oi);
            let xv = *pcm_in
                .get(idx)
                .ok_or_else(|| format!("IndexError: index {idx} out of range"))?;
            if xv != 0 {
                for (k, a) in acc.iter_mut().enumerate() {
                    let g = pg.get(k).copied().unwrap_or(0.0) * one_m
                        + tg.get(k).copied().unwrap_or(0.0) * alpha;
                    if g != 0.0 {
                        *a += (xv as f64) * g;
                    }
                }
            }
        }
        let lo = base.saturating_add(o.saturating_mul(12));
        let hi = lo.saturating_add(12);
        let slot = dst
            .get_mut(lo..hi)
            .ok_or_else(|| format!("IndexError: output index {lo} out of range"))?;
        clip_count += quantize_clip_into(&acc, slot);
        idx_seg += 1;
        s += 1;
        o += 1;
    }
    Ok(clip_count)
}

/// 一次调用渲染全部段，返回累计裁剪计数。
pub fn render_segments_fast(
    pcm_in: &[i64],
    in_ch: i64,
    dst: &mut [i16],
    segments: &[FastSegment],
) -> Result<i64, String> {
    let mut total_clip: i64 = 0;
    for (start, end, kind, routes, objs, ramp_dur) in segments {
        total_clip += if *kind == 0 {
            mix_static_fast(pcm_in, in_ch, routes, *start, *end, dst)?
        } else {
            mix_ramp_fast(pcm_in, in_ch, objs, *start, *end, *ramp_dur, dst)?
        };
    }
    Ok(total_clip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mix_static_fast_basic() {
        let pcm = [100i64, 200, 300, 400];
        let routes: Vec<FastRoute> = vec![(0, 0, 1.0), (1, 1, 1.0)];
        let mut dst = [0i16; 24];
        let clip = mix_static_fast(&pcm, 2, &routes, 0, 2, &mut dst).unwrap();
        assert_eq!(clip, 0);
        assert_eq!(dst[0], 100);
        assert_eq!(dst[1], 200);
        assert_eq!(dst[12], 300);
        assert_eq!(dst[13], 400);
    }

    #[test]
    fn mix_ramp_fast_interpolates() {
        let pcm = [1000i64, 1000];
        let objs: Vec<FastObj> = vec![(0, vec![1.0; 12], vec![0.0; 12])];
        let mut dst = [0i16; 24];
        let clip = mix_ramp_fast(&pcm, 1, &objs, 0, 2, 2, &mut dst).unwrap();
        // ramp_dur=2: 首样本 alpha=0.5 增益 0.5 → 500；次样本 alpha=1.0 增益 0 → 0
        assert_eq!(clip, 0);
        assert_eq!(dst[0], 500);
        assert_eq!(dst[12], 0);
    }

    #[test]
    fn render_segments_fast_combines() {
        let pcm = [100i64, 200, 300, 400];
        let segments: Vec<FastSegment> = vec![
            (0, 1, 0, vec![(0, 0, 1.0), (1, 1, 1.0)], vec![], 0),
            (1, 2, 1, vec![], vec![(0, vec![1.0; 12], vec![0.0; 12])], 2),
        ];
        let mut dst = [0i16; 24];
        let clip = render_segments_fast(&pcm, 2, &mut dst, &segments).unwrap();
        assert_eq!(clip, 0);
        assert_eq!(dst[0], 100);
        assert_eq!(dst[1], 200);
        assert_eq!(dst[12], 150);
    }

    #[test]
    fn empty_segment_short_circuits() {
        let pcm = [100i64];
        let routes: Vec<FastRoute> = vec![(999, 0, 1.0)]; // 越界 oi：空段不应触碰
        let mut dst = [0i16; 12];
        let clip = mix_static_fast(&pcm, 1, &routes, 5, 5, &mut dst).unwrap();
        assert_eq!(clip, 0);
        assert_eq!(dst, [0i16; 12]);
    }

    #[test]
    fn ramp_dur_zero_errors() {
        let pcm = [100i64];
        let objs: Vec<FastObj> = vec![];
        let mut dst = [0i16; 12];
        let err = mix_ramp_fast(&pcm, 1, &objs, 5, 5, 0, &mut dst).unwrap_err();
        assert!(err.contains("ZeroDivisionError"));
    }

    #[test]
    fn out_of_range_input_errors() {
        let pcm = [100i64];
        let routes: Vec<FastRoute> = vec![(999, 0, 1.0)];
        let mut dst = [0i16; 12];
        let err = mix_static_fast(&pcm, 1, &routes, 0, 1, &mut dst).unwrap_err();
        assert!(err.contains("IndexError"));
        assert!(err.contains("999"));
    }

    #[test]
    fn out_of_range_output_errors() {
        let pcm = [100i64];
        let routes: Vec<FastRoute> = vec![(0, 0, 1.0)];
        let mut dst = [0i16; 6]; // 不足 12 个
        let err = mix_static_fast(&pcm, 1, &routes, 0, 1, &mut dst).unwrap_err();
        assert!(err.contains("output index"));
    }

    #[test]
    fn clip_count_accumulates() {
        let pcm = [40000i64, 40000]; // 超过 32767，两个样本各裁剪一次
        let routes: Vec<FastRoute> = vec![(0, 0, 1.0)];
        let mut dst = [0i16; 24];
        let clip = mix_static_fast(&pcm, 1, &routes, 0, 2, &mut dst).unwrap();
        assert_eq!(clip, 2); // 两个样本各裁剪 1 通道
        assert_eq!(dst[0], 32767);
        assert_eq!(dst[12], 32767);
    }
}
