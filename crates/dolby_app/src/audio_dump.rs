//! AudioDump 的部分迁入：只放 `ac4_idle` 与 `drop_idle_ac4` 及其依赖。
//!
//! 其余方法（解析、codec 名单、播放器归因等）留在 2H-7-9。这里保持与
//! `app/src/org/lunaris/dolby/info/AudioDump.java` 的字符串切分语义一致：
//! `text.trim().split("\\s+")` 在空串上返回长度为 1 的 `[""]`。

use crate::ac4_probe::Ac4Probe;

/// 辅助程序 `ac4` 命令的回答是不是"日志有记录、却没有一个在解码"。
pub fn ac4_idle(text: Option<&str>) -> bool {
    let Some(text) = text else {
        return false;
    };
    let w = split_ws(text);
    w.len() >= 3 && w[0] == "ac4" && w[1] == "0" && w[2] == "1"
}

/// 把只是备着、没在解码的 AC4 解码器从名单里去掉。
pub fn drop_idle_ac4(names: Vec<String>, ac4_answer: Option<&str>) -> Vec<String> {
    if !ac4_idle(ac4_answer) {
        return names;
    }
    names
        .into_iter()
        .filter(|n| !Ac4Probe::probed_codec(n))
        .collect()
}

fn split_ws(text: &str) -> Vec<String> {
    let t = text.trim();
    if t.is_empty() {
        return vec![String::new()];
    }
    t.split_whitespace().map(|s| s.to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ac4_idle_distinguishes_idle_from_busy_or_malformed() {
        assert!(ac4_idle(Some("ac4 0 1")));
        assert!(ac4_idle(Some("  ac4 0 1  ")));
        assert!(!ac4_idle(Some("ac4 1 1")));
        assert!(!ac4_idle(Some("ac4 0 0")));
        assert!(!ac4_idle(Some("")));
        assert!(!ac4_idle(None));
    }

    #[test]
    fn drop_idle_ac4_removes_vendor_when_idle_only() {
        let names = vec![
            "c2.dolby.ac4.decoder".to_string(),
            "x".to_string(),
            "OMX.dolby.ac4.decoder.secure".to_string(),
        ];
        let out = drop_idle_ac4(names.clone(), Some("ac4 0 1"));
        assert_eq!(out, vec!["x".to_string()]);
    }

    #[test]
    fn drop_idle_ac4_keeps_list_when_not_idle() {
        let names = vec!["c2.dolby.ac4.decoder".to_string(), "x".to_string()];
        assert_eq!(drop_idle_ac4(names.clone(), Some("ac4 1 1")), names);
        assert_eq!(drop_idle_ac4(names.clone(), None), names);
        assert_eq!(drop_idle_ac4(names.clone(), Some("")), names);
    }
}
