//! 空间音频工具。
//!
//! - [`hp_bin`]：`tools/spatializer/hp_bin.py` 的纯 std 移植（HP_*.bin 参数表读取/改写）。
//! - [`sofa_room`]：`tools/spatializer/sofa2room.py` 的格式层纯 std 移植（房间模型分段校验、
//!   `node_dirs` 球面查表反推节点方向、HRIR 段读写、int16 量化）。SOFA 插值/重采样层未迁。
//!
//! 阶段 1 骨架注释：对应 `tools/spatializer/sofa2room.py` / `hp_bin.py`（SOFA/HRIR 转换）。

pub mod hp_bin;
pub mod sofa_room;
