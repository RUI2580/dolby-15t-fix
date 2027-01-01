//! AC-4 工具集（阶段 1 骨架）。
//!
//! 对应 `tests/ac4core/` 下的 `parse_oamd.py` / `render_714.py` /
//! `m4a_to_ac4bin.py` / `mkldr.py` / `verify_deploy.py` 等。
//! 渲染核心位于本模块 ac4_mix.rs。

#![forbid(unsafe_code)]

pub mod ac4_mix;
