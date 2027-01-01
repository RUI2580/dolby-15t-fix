//! 杜比 App 业务逻辑层（阶段 1 骨架）。
//!
//! 对应 `app/src/org/lunaris/dolby/**` 的解析与场景修正逻辑
//! （SceneFix / DeviceMemoryFix / AppProfileSource / Ac4SettingsRow / HeadTrack* 等）。
//! UI/Compose 层保留 Java 薄壳，本 crate 承接下沉的纯逻辑。
//! 阶段 1 仅建立骨架；阶段 2H-7-2 起下沉 `QuatMath` 纯姿态数学逻辑。

pub mod ac4_dsi;
pub mod ac4_probe;
pub mod audio_dump;
pub mod audio_names;
pub mod audio_text;
pub mod axis_calibration;
pub mod channel_layout;
pub mod head_mesh;
pub mod java_math;
pub mod object_codec;
pub mod playback_format;
pub mod playing;
pub mod playing_codec;
pub mod quat_math;
pub mod spatial_status;
