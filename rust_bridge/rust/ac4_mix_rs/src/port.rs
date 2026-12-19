//! The Rust port of `ac4_mix.py`.
//!
//! Byte-exact port of the two hottest sample-mixing loops extracted from
//! `render_714.py`. The only non-trivial semantic is Python's `round()`:
//! round-half-to-even (banker's rounding), which differs from Rust's
//! `f64::round()` (away-from-zero) at exact .5 boundaries.
//!
//! Tuple unpacking (`for oi, k, g in routes`) is lazy: it happens inside the
//! sample loop, so `start >= end` never touches `routes` at all — matching
//! Python, where an empty `range` skips the loop body entirely.

#![forbid(unsafe_code)]

use serde_json::Value;

/// Python `round(float)` -> int: round half to even (banker's rounding).
#[inline]
fn py_round(x: f64) -> i64 {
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

/// Python iteration over a container: `for x in v`.
/// Returns the iterated values; a scalar raises `'X' object is not iterable`.
fn py_iter(v: &Value) -> Result<Vec<Value>, String> {
    match v {
        Value::Array(a) => Ok(a.clone()),
        Value::Object(o) => {
            if let Some(t) = o.get("$tuple").and_then(|x| x.as_array()) {
                Ok(t.clone())
            } else if let Some(d) = o.get("$dict").and_then(|x| x.as_array()) {
                // dict with non-string keys: iterate keys (pair[0])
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
                // ordinary dict (string keys): iterate keys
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

/// Python `for a, b, c in elem` unpacking: iterate `elem` into items, then
/// require exactly 3. Returns the owned items so string iteration (which
/// yields fresh one-char strings) can be represented.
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

/// Quantize the 12 accumulators with half-even rounding and clip to i16 range.
#[inline]
fn quantize_clip(acc: &[f64; 12]) -> (Vec<i64>, i64) {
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

/// Port of `mix_static_segment` (`ac4_mix.py:10`).
pub fn mix_static_segment(
    pcm_in: Vec<i64>,
    in_ch: i64,
    routes: Value,
    start: i64,
    end: i64,
) -> Result<Value, String> {
    let mut out: Vec<i64> = Vec::new(); // no eager allocation: error cases return on first iteration
    let mut clip_count: i64 = 0;
    let mut s = start;
    while s < end {
        let in_base = s.wrapping_mul(in_ch) as usize;
        let mut acc = [0.0f64; 12];
        // Lazy container iteration + unpack: only when the sample loop actually runs.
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

// ---- Fast paths for the stateful Ac4Mixer PyClass -------------------------------
//
// The public functions above re-parse the sparse route/object table on every
// sample, matching the original Python source literally. The render loop calls
// these functions ~750 times with the SAME pcm buffer, so that literal form is
// wasteful: the table never changes inside one segment. These prepared variants
// parse the table ONCE per call and borrow `pcm_in` from a long-lived owner.
// For `start < end` the observable result is byte-identical to the functions
// above; for `start >= end` they short-circuit without touching the tables,
// preserving the lazy-loop error semantics.

type Route = (usize, usize, f64);
type Obj = (usize, Vec<f64>, Vec<f64>);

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

fn parse_routes(routes: &Value) -> Result<Vec<Route>, String> {
    let items = py_iter(routes)?;
    let mut parsed = Vec::with_capacity(items.len());
    for r in &items {
        let it = unpack3(r)?;
        parsed.push((as_i(&it[0]) as usize, as_i(&it[1]) as usize, as_f(&it[2])));
    }
    Ok(parsed)
}

fn parse_objs(active_objs: &Value) -> Result<Vec<Obj>, String> {
    let items = py_iter(active_objs)?;
    let mut parsed = Vec::with_capacity(items.len());
    for o in &items {
        let it = unpack3(o)?;
        parsed.push((as_i(&it[0]) as usize, gain_vec(&it[1]), gain_vec(&it[2])));
    }
    Ok(parsed)
}

#[inline]
fn empty_result() -> Value {
    serde_json::json!({ "$tuple": [Vec::<i64>::new(), 0i64] })
}

#[inline]
fn seg_capacity(start: i64, end: i64) -> usize {
    (end.saturating_sub(start).clamp(0, 1 << 16) as usize).saturating_mul(12)
}

/// Fast static mix: `pcm_in` is borrowed, routes parsed once per call.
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

/// Fast ramp mix: `pcm_in` is borrowed, active objects parsed once per call.
pub fn mix_ramp_prepared(
    pcm_in: &[i64],
    in_ch: i64,
    active_objs: &Value,
    start: i64,
    end: i64,
    ramp_dur: i64,
) -> Result<Value, String> {
    // Python computes inv_ramp before the loop: ramp_dur == 0 always raises,
    // even when start >= end. Keep that ordering.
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

/// Port of `mix_ramp_segment` (`ac4_mix.py:37`).
pub fn mix_ramp_segment(
    pcm_in: Vec<i64>,
    in_ch: i64,
    active_objs: Value,
    start: i64,
    end: i64,
    ramp_dur: i64,
) -> Result<Value, String> {
    // Python computes `inv_ramp = 1.0 / float(ramp_dur)` before the sample
    // loop, so ramp_dur == 0 raises ZeroDivisionError unconditionally.
    if ramp_dur == 0 {
        return Err("ZeroDivisionError: float division by zero".into());
    }
    let inv_ramp = 1.0f64 / (ramp_dur as f64);
    let mut out: Vec<i64> = Vec::new(); // no eager allocation: error cases return on first iteration
    let mut clip_count: i64 = 0;
    let mut idx_seg = 0i64;
    let mut s = start;
    while s < end {
        let alpha = 1.0f64.min(((idx_seg + 1) as f64) * inv_ramp);
        let one_m = 1.0 - alpha;
        let in_base = s.wrapping_mul(in_ch) as usize;
        let mut acc = [0.0f64; 12];
        // Lazy container iteration + unpack: inside the sample loop.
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

/// One-shot render: execute all segments against shared PCM, writing each
/// segment's mixed samples directly into one output buffer.
///
/// `segments`: list of `[start, end, kind, payload]`
///   kind 0 = static, payload = routes (list of `[oi, k, g]`)
///   kind 1 = ramp,   payload = `[active_objs, ramp_dur]`
/// Returns `{"$tuple": [out_i64_flat(total_samples*12), total_clip_count]}`.
///
/// This keeps the existing per-segment prepared kernels byte-for-byte; the
/// win is that all 15000 segment calls stay inside Rust and only one PyO3
/// round trip carries the segment table in and the finished buffer out.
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

// ---- Zero-copy streaming kernel for the batch `rust2` backend ------------------
//
// The JSON-based `render_all` above is correct but pays ~1M `serde_json::Value`
// allocations for a 7500-frame render. The batch path below is fed through
// PyO3's native tuple extraction instead: no JSON tree, no per-segment Python
// callback, and samples land directly in the final i16 buffer.

pub type FastRoute = (usize, usize, f64);
pub type FastObj = (usize, Vec<f64>, Vec<f64>);
pub type FastSegment = (
    i64,
    i64,
    i64,
    Vec<FastRoute>,
    Vec<FastObj>,
    i64,
);

/// Same half-even rounding and clipping as `quantize_clip`, but writes straight
/// into the destination slice instead of allocating a `Vec<i64>` per sample.
#[inline]
fn quantize_clip_into(acc: &[f64; 12], dst: &mut [i16]) -> i64 {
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

/// Static mix that appends directly into `dst` at sample offset `start`.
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

/// Ramp mix that appends directly into `dst` at sample offset `start`.
/// `ramp_dur == 0` raises before any other check, matching the Python source.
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

/// Render every segment in one Rust call. Each tuple is
/// `(start, end, kind, routes, active_objs, ramp_dur)`.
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
