//! 共享基础 crate：统一错误、日志门面、配置加载。
//!
//! 阶段 1 仅建立骨架与基础能力，不迁移业务逻辑。

pub mod config;
pub mod error;
pub mod log;
