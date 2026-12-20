//! 空间音频工具。
//!
//! - [`hp_bin`]：`tools/spatializer/hp_bin.py` 的纯 std 移植（HP_*.bin 参数表读取/改写）。
//! - `sofa2room`：尚未迁移（阶段 2F 后续）。
//!
//! 阶段 1 骨架注释：对应 `tools/spatializer/sofa2room.py` / `hp_bin.py`（SOFA/HRIR 转换）。

pub mod hp_bin;
