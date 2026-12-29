//! AC4 解码器是否真在解码的探测与结果缓存。
//!
//! 对应 `app/src/org/lunaris/dolby/info/Ac4Probe.java`。`synchronized` 在纯逻辑层
//! 换成 `&mut self`（线程安全由 JNI 调用方或后续集成层负责）。`now - at >= ttl` 按
//! Java 有符号 long 回绕 `(now as i64).wrapping_sub(at as i64)` 比较；`answer` 的
//! `null` 与 `""` 用 `Option` 区分。

use crate::audio_dump::drop_idle_ac4;
use std::fmt;

/// 问后台小程序失败的等价错误。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ac4IoError;

impl fmt::Display for Ac4IoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ac4 probe io error")
    }
}

/// 测试里换成假的。
pub trait Asker {
    fn ask(&mut self) -> Result<String, Ac4IoError>;
}

/// `synchronized` 的纯逻辑对应物。
#[derive(Debug)]
pub struct Ac4Probe {
    ttl: u64,
    key: Option<String>,
    at: u64,
    answer: Option<String>,
}

impl Ac4Probe {
    pub fn new(ttl_ms: u64) -> Self {
        Self {
            ttl: ttl_ms,
            key: None,
            at: 0,
            answer: None,
        }
    }

    /// 当前缓存的回答原文（没问过是 `None`）。
    pub fn answer(&self) -> Option<&str> {
        self.answer.as_deref()
    }

    /// 缓存作废。
    pub fn reset(&mut self) {
        self.key = None;
        self.answer = None;
        self.at = 0;
    }

    /// 精确的 `c2.dolby.ac4.decoder` / `OMX.dolby.ac4.decoder`（大小写不敏感，最多带 `.secure` 尾巴）。
    pub fn probed_codec(n: &str) -> bool {
        let mut x = n.to_lowercase();
        if x.ends_with(".secure") {
            x.truncate(x.len() - ".secure".len());
        }
        x == "c2.dolby.ac4.decoder" || x == "omx.dolby.ac4.decoder"
    }

    /// 去掉只是备着的 AC4 之后的名单；没有 AC4 就原样返回、不问。
    pub fn filter(
        &mut self,
        names: Vec<String>,
        key: &str,
        now: u64,
        asker: &mut dyn Asker,
    ) -> Vec<String> {
        let vendor = names.iter().any(|n| Self::probed_codec(n));
        if !vendor {
            self.key = None;
            self.answer = None;
            return names;
        }
        if self.answer.is_none()
            || self.key.as_deref() != Some(key)
            || (now as i64).wrapping_sub(self.at as i64) >= self.ttl as i64
        {
            self.answer = match asker.ask() {
                Ok(a) => Some(a),
                Err(_) => Some(String::new()),
            };
            self.key = Some(key.to_string());
            self.at = now;
        }
        drop_idle_ac4(names, self.answer.as_deref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FixedAsker {
        value: Option<String>,
        fail: bool,
        calls: usize,
    }

    impl Asker for FixedAsker {
        fn ask(&mut self) -> Result<String, Ac4IoError> {
            self.calls += 1;
            if self.fail {
                return Err(Ac4IoError);
            }
            self.value.clone().map(Ok).unwrap_or(Err(Ac4IoError))
        }
    }

    #[test]
    fn answer_none_before_ask_and_after_reset() {
        let mut p = Ac4Probe::new(1000);
        assert_eq!(p.answer(), None);
        p.reset();
        assert_eq!(p.answer(), None);
    }

    #[test]
    fn probed_codec_case_insensitive_and_secure_tail() {
        assert!(Ac4Probe::probed_codec("c2.dolby.ac4.decoder"));
        assert!(Ac4Probe::probed_codec("OMX.dolby.ac4.decoder"));
        assert!(Ac4Probe::probed_codec("Omx.Dolby.Ac4.Decoder.secure"));
        assert!(!Ac4Probe::probed_codec("c2.dolby.ac4.decoder.other"));
    }

    #[test]
    fn filter_without_vendor_does_not_ask() {
        let mut p = Ac4Probe::new(1000);
        let mut a = FixedAsker {
            value: Some("ac4 0 1".into()),
            fail: false,
            calls: 0,
        };
        let out = p.filter(vec!["c2.other".into()], "k", 0, &mut a);
        assert_eq!(out, vec!["c2.other".to_string()]);
        assert_eq!(a.calls, 0);
        assert_eq!(p.answer(), None);
    }

    #[test]
    fn filter_keeps_asked_answer_within_ttl() {
        let mut p = Ac4Probe::new(1000);
        let mut a = FixedAsker {
            value: Some("ac4 0 1".into()),
            fail: false,
            calls: 0,
        };
        let names = vec!["c2.dolby.ac4.decoder".into(), "x".into()];
        let out1 = p.filter(names.clone(), "k", 10, &mut a);
        assert_eq!(out1, vec!["x".to_string()]);
        assert_eq!(a.calls, 1);
        let mut a2 = FixedAsker {
            value: Some("ac4 1 1".into()),
            fail: false,
            calls: 0,
        };
        let out2 = p.filter(names, "k", 20, &mut a2);
        assert_eq!(out2, vec!["x".to_string()]);
        assert_eq!(a2.calls, 0);
    }

    #[test]
    fn filter_io_error_stores_empty_answer() {
        let mut p = Ac4Probe::new(1000);
        let mut a = FixedAsker {
            value: None,
            fail: true,
            calls: 0,
        };
        let out = p.filter(vec!["OMX.dolby.ac4.decoder".into()], "k", 0, &mut a);
        assert_eq!(out, vec!["OMX.dolby.ac4.decoder".to_string()]);
        assert_eq!(p.answer(), Some(""));
    }
}
