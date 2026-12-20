//! 统一错误类型。

use std::fmt;

/// 全项目统一错误。
#[derive(Debug)]
pub enum DolbyError {
    /// I/O 错误（读文件、写 zip 等）。
    Io(std::io::Error),
    /// 配置解析/校验错误。
    Config(String),
    /// 二进制/数据解析错误。
    Parse(String),
    /// 补丁（字节级修改）错误。
    Patch(String),
    /// 验证（重定位、字节对比等）错误。
    Verify(String),
    /// FFI / 设备端调用错误。
    Ffi(String),
    /// 其他内部错误。
    Internal(String),
}

impl fmt::Display for DolbyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DolbyError::Io(e) => write!(f, "IO 错误: {e}"),
            DolbyError::Config(m) => write!(f, "配置错误: {m}"),
            DolbyError::Parse(m) => write!(f, "解析错误: {m}"),
            DolbyError::Patch(m) => write!(f, "补丁错误: {m}"),
            DolbyError::Verify(m) => write!(f, "验证错误: {m}"),
            DolbyError::Ffi(m) => write!(f, "FFI 错误: {m}"),
            DolbyError::Internal(m) => write!(f, "内部错误: {m}"),
        }
    }
}

impl std::error::Error for DolbyError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            DolbyError::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for DolbyError {
    fn from(e: std::io::Error) -> Self {
        DolbyError::Io(e)
    }
}

/// 全项目统一 Result。
pub type Result<T> = std::result::Result<T, DolbyError>;
