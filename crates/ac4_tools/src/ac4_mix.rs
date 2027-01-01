//! AC-4 段混音快速内核（阶段 2B-2）。
//!
//! 零拷贝流式混合内核（历史出处：原 `ac4_mix_rs` crate 的 `src/port.rs`，该 crate 已于 2H-7-12 删除）：
//! `FastRoute` / `FastObj` / `FastSegment` 类型与
//! `mix_static_fast` / `mix_ramp_fast` / `render_segments_fast` 三个函数。
//!
//! 量化与舍入不在此复制实现，统一调用 `dolby_common::math::quantize_clip_into`
//! （半偶舍入 + i16 裁剪），保持单一事实来源。原 `port.rs` 不作修改。
//!
//! 阶段 2C-1 补齐依赖 `serde_json::Value` 的段级函数（`mix_static_segment` /
//! `mix_ramp_segment` / `prepared` 系列 / `render_all` / `parse_*`），全部置于
//! `#[cfg(feature = "json")]` 下；序列化结构与错误文案与 `port.rs` 逐字等价。

use dolby_common::math::quantize_clip_into;

#[cfg(feature = "json")]
use dolby_common::math::quantize_clip;
#[cfg(feature = "json")]
use serde_json::Value;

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

// ---- JSON-based segment API (阶段 2C-1) ------------------------------------
//
// 以下函数逐字移植自 `port.rs` 的 serde_json::Value 版本：Python 迭代语义、
// 三元组解包、取数/默认值、错误文案、start>=end 短路、ramp_dur==0 报错、
// 越界行为、clip_count 累计全部保持一致。量化调用 dolby_common::math::quantize_clip
// （与 port.rs 的本地 quantize_clip 等价），不复制实现。

#[cfg(feature = "json")]
type Route = (usize, usize, f64);
#[cfg(feature = "json")]
type Obj = (usize, Vec<f64>, Vec<f64>);

#[cfg(feature = "json")]
#[inline]
fn as_i(v: &Value) -> i64 {
    if let Some(i) = v.as_i64() {
        i
    } else if let Some(s) = v.get("$int").and_then(|x| x.as_str()) {
        s.parse::<i64>().unwrap_or(0)
    } else {
        v.as_f64().map(|f| f as i64).unwrap_or(0)
    }
}

#[cfg(feature = "json")]
#[inline]
fn as_f(v: &Value) -> f64 {
    if let Some(i) = v.as_i64() {
        i as f64
    } else if v.get("$int").is_some() {
        as_i(v) as f64
    } else if let Some(f) = v.as_f64() {
        f
    } else if let Some(s) = v.get("$num").and_then(|x| x.as_str()) {
        match s {
            "Infinity" => f64::INFINITY,
            "-Infinity" => f64::NEG_INFINITY,
            "-0" => -0.0,
            _ => f64::NAN,
        }
    } else {
        0.0
    }
}

/// Python 迭代语义：数组/元组/集合/dict 键/字符串逐字符，标量报错。
#[cfg(feature = "json")]
fn py_iter(v: &Value) -> Result<Vec<Value>, String> {
    match v {
        Value::Array(a) => Ok(a.clone()),
        Value::Object(o) => {
            if let Some(t) = o.get("$tuple").and_then(|x| x.as_array()) {
                Ok(t.clone())
            } else if let Some(d) = o.get("$dict").and_then(|x| x.as_array()) {
                Ok(d.iter().filter_map(|p| p.get(0).cloned()).collect())
            } else if let Some(s) = o.get("$set").and_then(|x| x.as_array()) {
                Ok(s.clone())
            } else if o.contains_key("$num") || o.contains_key("$int") || o.contains_key("$bytes") {
                let t = if o.contains_key("$int") {
                    "int"
                } else if o.contains_key("$bytes") {
                    "bytes"
                } else {
                    "float"
                };
                Err(format!("TypeError: '{t}' object is not iterable"))
            } else {
                Ok(o.keys().map(|k| Value::String(k.clone())).collect())
            }
        }
        Value::String(s) => Ok(s.chars().map(|c| Value::String(c.to_string())).collect()),
        Value::Null => Err("TypeError: 'NoneType' object is not iterable".into()),
        Value::Bool(_) => Err("TypeError: 'bool' object is not iterable".into()),
        Value::Number(n) => {
            let t = if n.is_i64() || n.is_u64() {
                "int"
            } else {
                "float"
            };
            Err(format!("TypeError: '{t}' object is not iterable"))
        }
    }
}

/// Python `for a, b, c in elem` 解包，要求恰好 3 项。
#[cfg(feature = "json")]
fn unpack3(v: &Value) -> Result<Vec<Value>, String> {
    let items = py_iter(v)?;
    let n = items.len();
    if n < 3 {
        return Err(format!(
            "ValueError: not enough values to unpack (expected 3, got {n})"
        ));
    }
    if n > 3 {
        return Err("ValueError: too many values to unpack (expected 3)".into());
    }
    Ok(items)
}

/// 静态段混音（逐样本解析 routes，与 Python 源字面等价）。
#[cfg(feature = "json")]
pub fn mix_static_segment(
    pcm_in: Vec<i64>,
    in_ch: i64,
    routes: Value,
    start: i64,
    end: i64,
) -> Result<Value, String> {
    let mut out: Vec<i64> = Vec::new();
    let mut clip_count: i64 = 0;
    let mut s = start;
    while s < end {
        let in_base = s.wrapping_mul(in_ch) as usize;
        let mut acc = [0.0f64; 12];
        let route_items = py_iter(&routes)?;
        for r in &route_items {
            let it = unpack3(r)?;
            let oi = as_i(&it[0]) as usize;
            let k = as_i(&it[1]) as usize;
            let g = as_f(&it[2]);
            let idx = in_base.wrapping_add(oi);
            let xv = *pcm_in
                .get(idx)
                .ok_or_else(|| format!("IndexError: index {idx} out of range"))?;
            if k < 12 {
                acc[k] += (xv as f64) * g;
            }
        }
        let (part, cc) = quantize_clip(&acc);
        out.extend(part);
        clip_count += cc;
        s += 1;
    }
    Ok(serde_json::json!({ "$tuple": [out, clip_count] }))
}

#[cfg(feature = "json")]
#[inline]
fn gain_vec(v: &Value) -> Vec<f64> {
    match v {
        Value::Array(a) => a.iter().map(as_f).collect(),
        Value::Object(m) => m
            .get("$tuple")
            .and_then(|x| x.as_array())
            .map(|a| a.iter().map(as_f).collect())
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

#[cfg(feature = "json")]
fn parse_routes(routes: &Value) -> Result<Vec<Route>, String> {
    let items = py_iter(routes)?;
    let mut parsed = Vec::with_capacity(items.len());
    for r in &items {
        let it = unpack3(r)?;
        parsed.push((as_i(&it[0]) as usize, as_i(&it[1]) as usize, as_f(&it[2])));
    }
    Ok(parsed)
}

#[cfg(feature = "json")]
fn parse_objs(active_objs: &Value) -> Result<Vec<Obj>, String> {
    let items = py_iter(active_objs)?;
    let mut parsed = Vec::with_capacity(items.len());
    for o in &items {
        let it = unpack3(o)?;
        parsed.push((as_i(&it[0]) as usize, gain_vec(&it[1]), gain_vec(&it[2])));
    }
    Ok(parsed)
}

#[cfg(feature = "json")]
#[inline]
fn empty_result() -> Value {
    serde_json::json!({ "$tuple": [Vec::<i64>::new(), 0i64] })
}

#[cfg(feature = "json")]
#[inline]
fn seg_capacity(start: i64, end: i64) -> usize {
    (end.saturating_sub(start).clamp(0, 1 << 16) as usize).saturating_mul(12)
}

/// 静态段（routes 解析一次），start>=end 短路不触碰路由表。
#[cfg(feature = "json")]
pub fn mix_static_prepared(
    pcm_in: &[i64],
    in_ch: i64,
    routes: &Value,
    start: i64,
    end: i64,
) -> Result<Value, String> {
    if start >= end {
        return Ok(empty_result());
    }
    let parsed = parse_routes(routes)?;
    let mut out = Vec::with_capacity(seg_capacity(start, end));
    let mut clip_count: i64 = 0;
    let mut s = start;
    while s < end {
        let in_base = s.wrapping_mul(in_ch) as usize;
        let mut acc = [0.0f64; 12];
        for &(oi, k, g) in &parsed {
            let idx = in_base.wrapping_add(oi);
            let xv = *pcm_in
                .get(idx)
                .ok_or_else(|| format!("IndexError: index {idx} out of range"))?;
            if k < 12 {
                acc[k] += (xv as f64) * g;
            }
        }
        let (part, cc) = quantize_clip(&acc);
        out.extend(part);
        clip_count += cc;
        s += 1;
    }
    Ok(serde_json::json!({ "$tuple": [out, clip_count] }))
}

/// 斜坡段（逐样本解析对象表，与 Python 源字面等价）。
#[cfg(feature = "json")]
pub fn mix_ramp_segment(
    pcm_in: Vec<i64>,
    in_ch: i64,
    active_objs: Value,
    start: i64,
    end: i64,
    ramp_dur: i64,
) -> Result<Value, String> {
    if ramp_dur == 0 {
        return Err("ZeroDivisionError: float division by zero".into());
    }
    let inv_ramp = 1.0f64 / (ramp_dur as f64);
    let mut out: Vec<i64> = Vec::new();
    let mut clip_count: i64 = 0;
    let mut idx_seg = 0i64;
    let mut s = start;
    while s < end {
        let alpha = 1.0f64.min(((idx_seg + 1) as f64) * inv_ramp);
        let one_m = 1.0 - alpha;
        let in_base = s.wrapping_mul(in_ch) as usize;
        let mut acc = [0.0f64; 12];
        let obj_items = py_iter(&active_objs)?;
        for o in &obj_items {
            let it = unpack3(o)?;
            let oi = as_i(&it[0]) as usize;
            let pg: Vec<f64> = match &it[1] {
                Value::Array(a) => a.iter().map(as_f).collect(),
                Value::Object(m) => m
                    .get("$tuple")
                    .and_then(|x| x.as_array())
                    .map(|a| a.iter().map(as_f).collect())
                    .unwrap_or_default(),
                _ => Vec::new(),
            };
            let tg: Vec<f64> = match &it[2] {
                Value::Array(a) => a.iter().map(as_f).collect(),
                Value::Object(m) => m
                    .get("$tuple")
                    .and_then(|x| x.as_array())
                    .map(|a| a.iter().map(as_f).collect())
                    .unwrap_or_default(),
                _ => Vec::new(),
            };
            let idx = in_base.wrapping_add(oi);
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
        let (part, cc) = quantize_clip(&acc);
        out.extend(part);
        clip_count += cc;
        idx_seg += 1;
        s += 1;
    }
    Ok(serde_json::json!({ "$tuple": [out, clip_count] }))
}

/// 斜坡段（对象表解析一次），ramp_dur==0 在 start>=end 判断之前报错。
#[cfg(feature = "json")]
pub fn mix_ramp_prepared(
    pcm_in: &[i64],
    in_ch: i64,
    active_objs: &Value,
    start: i64,
    end: i64,
    ramp_dur: i64,
) -> Result<Value, String> {
    if ramp_dur == 0 {
        return Err("ZeroDivisionError: float division by zero".into());
    }
    if start >= end {
        return Ok(empty_result());
    }
    let parsed = parse_objs(active_objs)?;
    let inv_ramp = 1.0f64 / (ramp_dur as f64);
    let mut out = Vec::with_capacity(seg_capacity(start, end));
    let mut clip_count: i64 = 0;
    let mut idx_seg = 0i64;
    let mut s = start;
    while s < end {
        let alpha = 1.0f64.min(((idx_seg + 1) as f64) * inv_ramp);
        let one_m = 1.0 - alpha;
        let in_base = s.wrapping_mul(in_ch) as usize;
        let mut acc = [0.0f64; 12];
        for (oi, pg, tg) in &parsed {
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
        let (part, cc) = quantize_clip(&acc);
        out.extend(part);
        clip_count += cc;
        idx_seg += 1;
        s += 1;
    }
    Ok(serde_json::json!({ "$tuple": [out, clip_count] }))
}

/// 一次渲染全部段：段表用 JSON 传入，结果写回共享输出缓冲。
#[cfg(feature = "json")]
pub fn render_all(
    pcm_in: &[i64],
    in_ch: i64,
    total_samples: i64,
    segments: &Value,
) -> Result<Value, String> {
    let segs = py_iter(segments)?;
    let n = (total_samples as usize).saturating_mul(12);
    let mut out: Vec<i64> = vec![0i64; n];
    let mut total_clip: i64 = 0;
    for sv in &segs {
        let row = py_iter(sv)?;
        if row.len() < 4 {
            return Err("ValueError: segment needs [start,end,kind,payload]".into());
        }
        let start = as_i(&row[0]);
        let end = as_i(&row[1]);
        let kind = as_i(&row[2]);
        if start >= end {
            continue;
        }
        let seg_out_val = if kind == 0 {
            mix_static_prepared(pcm_in, in_ch, &row[3], start, end)?
        } else {
            let rp = py_iter(&row[3])?;
            if rp.len() < 2 {
                return Err("ValueError: ramp payload needs [objs,ramp_dur]".into());
            }
            mix_ramp_prepared(pcm_in, in_ch, &rp[0], start, end, as_i(&rp[1]))?
        };
        let pair = py_iter(&seg_out_val)?;
        let nums = py_iter(&pair[0])?;
        let c = as_i(&pair[1]);
        let base = (start as usize).saturating_mul(12);
        for (j, vv) in nums.iter().enumerate() {
            let idx = base + j;
            if idx >= out.len() {
                return Err(format!("IndexError: output index {idx} out of range"));
            }
            out[idx] = as_i(vv);
        }
        total_clip += c;
    }
    Ok(serde_json::json!({ "$tuple": [out, total_clip] }))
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

    // ---- 阶段 2C-1: json 段函数单测 ----------------------------------------

    #[cfg(feature = "json")]
    #[test]
    fn json_static_segment_matches_prepared() {
        let pcm = vec![100i64, 200, 300, 400];
        let routes = serde_json::json!([[0, 0, 1.0], [1, 1, 1.0]]);
        let a = mix_static_segment(pcm.clone(), 2, routes.clone(), 0, 2).unwrap();
        let b = mix_static_prepared(&pcm, 2, &routes, 0, 2).unwrap();
        assert_eq!(a, b);
        let t = a.get("$tuple").unwrap().as_array().unwrap();
        assert_eq!(t[1].as_i64(), Some(0));
        assert_eq!(t[0].as_array().unwrap()[0].as_i64(), Some(100));
    }

    #[cfg(feature = "json")]
    #[test]
    fn json_ramp_segment_matches_prepared() {
        let pcm = vec![1000i64, 1000];
        let gains = serde_json::Value::Array(vec![serde_json::json!(1.0); 12]);
        let zeros = serde_json::Value::Array(vec![serde_json::json!(0.0); 12]);
        let objs = serde_json::json!([[0, gains, zeros]]);
        let a = mix_ramp_segment(pcm.clone(), 1, objs.clone(), 0, 2, 2).unwrap();
        let b = mix_ramp_prepared(&pcm, 1, &objs, 0, 2, 2).unwrap();
        assert_eq!(a, b);
        let t = a.get("$tuple").unwrap().as_array().unwrap();
        assert_eq!(t[0].as_array().unwrap()[0].as_i64(), Some(500));
    }

    #[cfg(feature = "json")]
    #[test]
    fn json_render_all_multi_segment_clip_count() {
        let pcm = vec![40000i64, 40000];
        let segments = serde_json::json!([[0, 1, 0, [[0, 0, 1.0]]], [1, 2, 0, [[0, 0, 1.0]]]]);
        let out = render_all(&pcm, 1, 2, &segments).unwrap();
        let t = out.get("$tuple").unwrap().as_array().unwrap();
        let nums = t[0].as_array().unwrap();
        assert_eq!(nums.len(), 24);
        assert_eq!(nums[0].as_i64(), Some(32767));
        assert_eq!(nums[12].as_i64(), Some(32767));
        assert_eq!(t[1].as_i64(), Some(2)); // 两段各裁剪一次
    }

    #[cfg(feature = "json")]
    #[test]
    fn json_parse_routes_objs_ok_and_err() {
        let routes = serde_json::json!([[0, 1, 0.5], [2, 3, 1.0]]);
        let r = parse_routes(&routes).unwrap();
        assert_eq!(r, vec![(0, 1, 0.5), (2, 3, 1.0)]);
        let objs = serde_json::json!([[0, [1.0, 2.0], [0.0]]]);
        let o = parse_objs(&objs).unwrap();
        assert_eq!(o.len(), 1);
        assert_eq!(o[0].0, 0);
        assert_eq!(o[0].1, vec![1.0, 2.0]);
        // 二元组无法解包成三元组
        let bad = serde_json::json!([[0, 1]]);
        assert!(
            parse_routes(&bad)
                .unwrap_err()
                .contains("not enough values")
        );
        // 标量不可迭代
        assert!(
            parse_objs(&serde_json::json!(42))
                .unwrap_err()
                .contains("not iterable")
        );
        // dict 的 $dict 键序列
        let dict = serde_json::json!({"$dict": [["k", 1], ["v", 2]]});
        let keys = py_iter(&dict).unwrap();
        assert_eq!(keys, vec![serde_json::json!("k"), serde_json::json!("v")]);
    }

    #[cfg(feature = "json")]
    #[test]
    fn json_empty_and_start_ge_end() {
        let pcm = vec![100i64];
        let routes = serde_json::json!([[999, 0, 1.0]]); // 越界 oi：空段不应触碰
        let a = mix_static_segment(pcm.clone(), 1, routes.clone(), 5, 5).unwrap();
        let b = mix_static_prepared(&pcm, 1, &routes, 5, 5).unwrap();
        assert_eq!(a, b);
        assert_eq!(a, serde_json::json!({"$tuple": [[], 0]}));
        let a2 = mix_static_segment(pcm.clone(), 1, routes.clone(), 3, 1).unwrap();
        let b2 = mix_static_prepared(&pcm, 1, &routes, 3, 1).unwrap();
        assert_eq!(a2, b2);
    }

    #[cfg(feature = "json")]
    #[test]
    fn json_ramp_dur_zero_and_oob() {
        let pcm = vec![100i64];
        let objs = serde_json::json!([]);
        // ramp_dur==0 在 prepared 里先于 start>=end 报错
        assert!(
            mix_ramp_prepared(&pcm, 1, &objs, 5, 5, 0)
                .unwrap_err()
                .contains("ZeroDivisionError")
        );
        assert!(
            mix_ramp_segment(pcm.clone(), 1, objs.clone(), 5, 5, 0)
                .unwrap_err()
                .contains("ZeroDivisionError")
        );
        // 输入越界
        let bad = serde_json::json!([[999, [1.0], [0.0]]]);
        let e = mix_ramp_prepared(&pcm, 1, &bad, 0, 1, 2).unwrap_err();
        assert!(e.contains("IndexError") && e.contains("999"));
        let e2 = mix_static_segment(pcm.clone(), 1, serde_json::json!([[999, 0, 1.0]]), 0, 1)
            .unwrap_err();
        assert!(e2.contains("IndexError") && e2.contains("999"));
        // render_all 输出越界：start*12 超出 total_samples*12
        // 注意 pcm 必须足够长，否则先在输入侧 IndexError 而非输出侧
        let pcm_long = vec![100i64; 5];
        let segs = serde_json::json!([[3, 4, 0, [[0, 0, 1.0]]]]);
        assert!(
            render_all(&pcm_long, 1, 1, &segs)
                .unwrap_err()
                .contains("output index")
        );
    }
}
