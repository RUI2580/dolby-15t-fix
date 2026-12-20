//! 配置加载：对应 `module/config.conf` 的 key=value 风格。
//!
//! 阶段 1 为纯标准库骨架：手动解析/序列化 key=value，不依赖 serde，
//! 保证宿主机无链接器环境也能 `cargo check`/`cargo test`。
//! 业务字段在迁移阶段逐步补齐，当前字段为占位默认值。

use std::fs;
use std::path::Path;

use crate::error::{DolbyError, Result};

/// 模块配置（对应 `module/config.conf` 的键）。
///
/// 当前为骨架：字段保留，语义在迁移阶段补齐，默认值不改变原行为。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DolbyConfig {
    pub freeze_oplus: bool,
    pub fix_ac3: bool,
    pub fix_spat: bool,
    pub ac4_mc: bool,
    pub ac4_ims: u8,
    pub ac4_tune: u8,
    pub hrir: u8,
}

impl DolbyConfig {
    /// 从 key=value 文本加载（与 `module/config.conf` 风格一致）。
    ///
    /// 忽略空行与 `#` 注释；未知键忽略，保持向前兼容。
    pub fn load_from_text(text: &str) -> Result<Self> {
        let mut cfg = DolbyConfig::default();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (k, v) = line
                .split_once('=')
                .ok_or_else(|| DolbyError::Config(format!("无法解析配置行: {line}")))?;
            let (k, v) = (k.trim(), v.trim());
            match k {
                "FREEZE_OPLUS" => cfg.freeze_oplus = v == "1",
                "FIX_AC3" => cfg.fix_ac3 = v == "1",
                "FIX_SPAT" => cfg.fix_spat = v == "1",
                "AC4_MC" => cfg.ac4_mc = v == "1",
                "AC4_IMS" => cfg.ac4_ims = v.parse().unwrap_or(0),
                "AC4_TUNE" => cfg.ac4_tune = v.parse().unwrap_or(0),
                "HRIR" => cfg.hrir = v.parse().unwrap_or(0),
                _ => {} // 未知键忽略
            }
        }
        Ok(cfg)
    }

    /// 从文件加载。
    pub fn load(path: &Path) -> Result<Self> {
        let text = fs::read_to_string(path)?;
        Self::load_from_text(&text)
    }

    /// 序列化为 key=value 文本（与 `config.conf` 风格一致）。
    pub fn save_to_text(&self) -> String {
        let mut s = String::new();
        s.push_str(&format!("FREEZE_OPLUS={}\n", u8::from(self.freeze_oplus)));
        s.push_str(&format!("FIX_AC3={}\n", u8::from(self.fix_ac3)));
        s.push_str(&format!("FIX_SPAT={}\n", u8::from(self.fix_spat)));
        s.push_str(&format!("AC4_MC={}\n", u8::from(self.ac4_mc)));
        s.push_str(&format!("AC4_IMS={}\n", self.ac4_ims));
        s.push_str(&format!("AC4_TUNE={}\n", self.ac4_tune));
        s.push_str(&format!("HRIR={}\n", self.hrir));
        s
    }
}

#[cfg(test)]
mod tests {
    use super::DolbyConfig;

    #[test]
    fn parse_key_value_text() {
        let text = "# comment\nFREEZE_OPLUS=1\nFIX_AC3=0\nAC4_IMS=2\nAC4_TUNE=3\nHRIR=1\n";
        let cfg = DolbyConfig::load_from_text(text).expect("解析应成功");
        assert!(cfg.freeze_oplus);
        assert!(!cfg.fix_ac3);
        assert_eq!(cfg.ac4_ims, 2);
        assert_eq!(cfg.ac4_tune, 3);
        assert_eq!(cfg.hrir, 1);
    }

    #[test]
    fn ignore_unknown_keys_and_blanks() {
        let text = "\nUNKNOWN_KEY=9\nFIX_SPAT=1\n";
        let cfg = DolbyConfig::load_from_text(text).expect("解析应成功");
        assert!(cfg.fix_spat);
        assert_eq!(cfg.ac4_mc, false);
    }

    #[test]
    fn roundtrip_text() {
        let cfg = DolbyConfig {
            freeze_oplus: true,
            fix_ac3: true,
            fix_spat: false,
            ac4_mc: true,
            ac4_ims: 2,
            ac4_tune: 3,
            hrir: 1,
        };
        let text = cfg.save_to_text();
        let parsed = DolbyConfig::load_from_text(&text).expect("回环解析应成功");
        assert_eq!(cfg, parsed);
    }

    #[test]
    fn reject_malformed_line() {
        let err = DolbyConfig::load_from_text("NO_EQUALS_HERE");
        assert!(err.is_err());
    }
}
