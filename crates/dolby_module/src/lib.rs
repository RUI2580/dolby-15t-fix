//! `dolby_module`：KernelSU 模块的 Rust 侧只读配置与状态判定。
//!
//! 本轮仅承接 `module/common.sh` 的 `conf` / `conf_tune` 与 `module/action.sh` 的
//! 只读状态摘要；`early.sh` / `gate.sh` 的防变砖 mount/NoMount 逻辑保留 shell。

pub mod conf;

pub use conf::{KEYS, PRIMARY_KEYS, get, get_bool, get_tune, status_summary, to_common_config};

/// 默认配置文件路径（KernelSU 模块内）。
pub const DEFAULT_CONFIG_PATH: &str = "/data/adb/modules/dolby_tinglan_15t/config.conf";

/// 子命令未实现的退出码（本轮 `init`/`check`/`start`/`set-*` 均返回此值）。
pub const EXIT_UNIMPLEMENTED: i32 = 2;

/// 运行状态错误退出码（如配置文件读取失败）。
pub const EXIT_ERROR: i32 = 1;
