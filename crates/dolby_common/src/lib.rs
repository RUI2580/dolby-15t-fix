//! 共享基础 crate：统一错误、日志门面、配置加载、纯 std 数学原语。
//!
//! 阶段 1 仅建立骨架与基础能力；阶段 2B-1 起逐项迁移纯 std 算法原语。

pub mod config;
pub mod error;
pub mod log;
pub mod math;
