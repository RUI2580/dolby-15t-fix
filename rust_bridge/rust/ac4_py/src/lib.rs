//! Python bindings for `ac4_mix.py`: generated from the signatures in `port.rs` by rust-anything.
//! Regenerate with `rust-anything refresh` after changing them.
//!
//! Phase 2C-2: binding layer moved verbatim from `ac4_mix_rs`; the numerical core now lives in
//! `ac4_tools::ac4_mix`. `ac4_mix_rs` is kept untouched as the rollback baseline.

#![forbid(unsafe_code)]

use pyo3::prelude::*;
use pyo3::types::PyBytes;

pub mod pyconv;
pub mod pynum;

#[allow(unused_imports)]
use pynum::Num;

fn error(message: String) -> PyErr {
    use pyo3::exceptions as e;
    let (kind, text) = message.split_once(": ").unwrap_or(("", message.as_str()));
    let text = text.to_string();
    match kind {
        "TypeError" => e::PyTypeError::new_err(text),
        "KeyError" => e::PyKeyError::new_err(text),
        "IndexError" => e::PyIndexError::new_err(text),
        "OverflowError" => e::PyOverflowError::new_err(text),
        "ZeroDivisionError" => e::PyZeroDivisionError::new_err(text),
        "AttributeError" => e::PyAttributeError::new_err(text),
        "RuntimeError" => e::PyRuntimeError::new_err(text),
        "NotImplementedError" => e::PyNotImplementedError::new_err(text),
        "LookupError" => e::PyLookupError::new_err(text),
        "ArithmeticError" => e::PyArithmeticError::new_err(text),
        "UnicodeError" => e::PyUnicodeError::new_err(text),
        "ValueError" => e::PyValueError::new_err(text),
        _ => e::PyValueError::new_err(message),
    }
}

fn mix_static_segment_inner(
    pcm_in: Vec<i64>,
    in_ch: i64,
    routes: Bound<'_, PyAny>,
    start: i64,
    end: i64,
) -> Result<serde_json::Value, String> {
    let routes: serde_json::Value = crate::pyconv::from_py(&routes)?;
    let out = ac4_tools::ac4_mix::mix_static_segment(pcm_in, in_ch, routes, start, end)?;
    Ok(out)
}

/// `mix_static_segment`.
#[pyfunction]
#[pyo3(name = "mix_static_segment", signature = (pcm_in, in_ch, routes, start, end))]
fn mix_static_segment(
    py: Python<'_>,
    pcm_in: Vec<i64>,
    in_ch: i64,
    routes: Bound<'_, PyAny>,
    start: i64,
    end: i64,
) -> PyResult<Py<PyAny>> {
    mix_static_segment_inner(pcm_in, in_ch, routes, start, end)
        .map_err(error)
        .and_then(|v| crate::pyconv::ToPy::to_py(&v, py))
}

fn mix_ramp_segment_inner(
    pcm_in: Vec<i64>,
    in_ch: i64,
    active_objs: Bound<'_, PyAny>,
    start: i64,
    end: i64,
    ramp_dur: i64,
) -> Result<serde_json::Value, String> {
    let active_objs: serde_json::Value = crate::pyconv::from_py(&active_objs)?;
    let out =
        ac4_tools::ac4_mix::mix_ramp_segment(pcm_in, in_ch, active_objs, start, end, ramp_dur)?;
    Ok(out)
}

/// `mix_ramp_segment`.
#[pyfunction]
#[pyo3(name = "mix_ramp_segment", signature = (pcm_in, in_ch, active_objs, start, end, ramp_dur))]
fn mix_ramp_segment(
    py: Python<'_>,
    pcm_in: Vec<i64>,
    in_ch: i64,
    active_objs: Bound<'_, PyAny>,
    start: i64,
    end: i64,
    ramp_dur: i64,
) -> PyResult<Py<PyAny>> {
    mix_ramp_segment_inner(pcm_in, in_ch, active_objs, start, end, ramp_dur)
        .map_err(error)
        .and_then(|v| crate::pyconv::ToPy::to_py(&v, py))
}

/// Stateful mixer. Holds `pcm_in` for the whole render so the ~750 per-frame
/// segment calls never re-copy the PCM buffer (the naive per-call binding was
/// measured 53.7x slower than Python at 384000 samples for exactly this reason).
/// Construction converts the buffer once; each method reuses it.
#[pyclass]
struct Ac4Mixer {
    pcm: Vec<i64>,
    in_ch: i64,
}

#[pymethods]
impl Ac4Mixer {
    #[new]
    fn new(pcm_in: Vec<i64>, in_ch: i64) -> Self {
        Ac4Mixer { pcm: pcm_in, in_ch }
    }

    fn mix_static_segment(
        &self,
        py: Python<'_>,
        routes: Bound<'_, PyAny>,
        start: i64,
        end: i64,
    ) -> PyResult<Py<PyAny>> {
        let routes_v: serde_json::Value = crate::pyconv::from_py(&routes).map_err(error)?;
        ac4_tools::ac4_mix::mix_static_prepared(&self.pcm, self.in_ch, &routes_v, start, end)
            .map_err(error)
            .and_then(|v| crate::pyconv::ToPy::to_py(&v, py))
    }

    fn mix_ramp_segment(
        &self,
        py: Python<'_>,
        active_objs: Bound<'_, PyAny>,
        start: i64,
        end: i64,
        ramp_dur: i64,
    ) -> PyResult<Py<PyAny>> {
        let objs_v: serde_json::Value = crate::pyconv::from_py(&active_objs).map_err(error)?;
        ac4_tools::ac4_mix::mix_ramp_prepared(&self.pcm, self.in_ch, &objs_v, start, end, ramp_dur)
            .map_err(error)
            .and_then(|v| crate::pyconv::ToPy::to_py(&v, py))
    }

    fn render_all(
        &self,
        py: Python<'_>,
        total_samples: i64,
        segments: Bound<'_, PyAny>,
    ) -> PyResult<Py<PyAny>> {
        let segs_v: serde_json::Value = crate::pyconv::from_py(&segments).map_err(error)?;
        let result = ac4_tools::ac4_mix::render_all(&self.pcm, self.in_ch, total_samples, &segs_v)
            .map_err(error)?;
        crate::pyconv::ToPy::to_py(&result, py)
    }
}

/// Batch render path for the `rust2` backend. The Python side plans segments
/// exactly as before, then hands all of them over in ONE PyO3 call using native
/// tuple extraction (no `serde_json::Value`), so ~1M nested Python objects no
/// longer get cloned into a JSON tree. Samples are quantized straight into the
/// final i16 buffer and returned once as raw little-endian bytes.
#[pyclass]
struct Ac4Stream {
    pcm: Vec<i64>,
    in_ch: i64,
    out: Vec<i16>,
    clip: i64,
}

#[pymethods]
impl Ac4Stream {
    #[new]
    fn new(pcm_in: Vec<i64>, in_ch: i64, total_samples: i64) -> Self {
        let n = (total_samples as usize).saturating_mul(12);
        Ac4Stream {
            pcm: pcm_in,
            in_ch,
            out: vec![0i16; n],
            clip: 0,
        }
    }

    /// Each segment: `(start, end, kind, routes, active_objs, ramp_dur)`.
    /// kind 0 = static (routes used), kind 1 = ramp (objs + ramp_dur used).
    fn render(&mut self, segments: Vec<ac4_tools::ac4_mix::FastSegment>) -> PyResult<i64> {
        let clip = ac4_tools::ac4_mix::render_segments_fast(
            &self.pcm,
            self.in_ch,
            &mut self.out,
            &segments,
        )
        .map_err(error)?;
        self.clip = clip;
        Ok(clip)
    }

    /// Return `(raw_i16_bytes, total_clip_count)`; bytes use native endianness,
    /// matching `array.array("h").tobytes()` on this platform.
    fn finish<'py>(&self, py: Python<'py>) -> PyResult<(Bound<'py, PyBytes>, i64)> {
        let mut raw = Vec::with_capacity(self.out.len().saturating_mul(2));
        for &v in &self.out {
            raw.extend_from_slice(&v.to_ne_bytes());
        }
        Ok((PyBytes::new(py, &raw), self.clip))
    }
}

#[pymodule]
#[pyo3(name = "_native")]
fn native_module(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(mix_static_segment, m)?)?;
    m.add_function(wrap_pyfunction!(mix_ramp_segment, m)?)?;
    m.add_class::<Ac4Mixer>()?;
    m.add_class::<Ac4Stream>()?;
    Ok(())
}
