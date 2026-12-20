//! 日志门面（阶段 1 骨架）。
//!
//! 阶段 1 用标准库实现，不引入额外依赖，保证离线可构建。
//! 后续如需结构化日志，可替换为 `log`/`tracing` 等，接口保持兼容。

/// 日志级别。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Debug,
    Info,
    Warn,
    Error,
}

impl Level {
    pub fn as_str(&self) -> &'static str {
        match self {
            Level::Debug => "DEBUG",
            Level::Info => "INFO",
            Level::Warn => "WARN",
            Level::Error => "ERROR",
        }
    }
}

/// 输出一行日志到 stderr（带级别前缀）。
///
/// 二进制 crate 在启动时可按需覆盖输出目标；阶段 1 直接写 stderr。
pub fn log(level: Level, message: &str) {
    eprintln!("[{}] {}", level.as_str(), message);
}

/// 便捷宏：debug 日志。
#[macro_export]
macro_rules! debug {
    ($($arg:tt)*) => { $crate::log::log($crate::log::Level::Debug, &format!($($arg)*)) };
}

/// 便捷宏：info 日志。
#[macro_export]
macro_rules! info {
    ($($arg:tt)*) => { $crate::log::log($crate::log::Level::Info, &format!($($arg)*)) };
}

/// 便捷宏：warn 日志。
#[macro_export]
macro_rules! warn {
    ($($arg:tt)*) => { $crate::log::log($crate::log::Level::Warn, &format!($($arg)*)) };
}

/// 便捷宏：error 日志。
#[macro_export]
macro_rules! error {
    ($($arg:tt)*) => { $crate::log::log($crate::log::Level::Error, &format!($($arg)*)) };
}
