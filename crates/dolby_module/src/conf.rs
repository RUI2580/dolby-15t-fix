//! `module/common.sh` 的 `conf` / `conf_tune` 与 `module/action.sh` 只读状态摘要的纯 Rust 等价实现。
//!
//! 语义严格对齐 shell 的 `sed -n "s/^$1=\([01]\).*/\1/p" ... | tail -n 1`：
//! - 行首锚定，键名区分大小写，`=` 后紧跟 0/1（或 `conf_tune` 的 0..3）；
//! - 允许尾部任意字符，`HRIR=2abc` 取 `2`；`HRIR= 2` 不匹配；
//! - 注释行（`^#`）与空行自然不匹配；未知行直接忽略，不报错；
//! - 多次出现时**最后一个匹配生效**；缺键/非法值返回 `None`。
//!
//! 这与 `dolby_common::config::DolbyConfig::load_from_text` 不同（后者要求每行都有 `=`，
//! 会 trim 空白，非法数字回退 0，且缺少 ATMOS_GAME/AUDIO_INFO/SAVE_LOG），故此处按 shell
//! 语义新写原始键值读取，并通过 `to_common_config` 复用 `DolbyConfig` 类型承载 7 个重叠键。

use dolby_common::config::DolbyConfig;

/// 本轮重点关注的 6 个键（对应 2H-7-1 范围）。
pub const PRIMARY_KEYS: [&str; 6] = [
    "FREEZE_OPLUS",
    "FIX_SPAT",
    "HRIR",
    "ATMOS_GAME",
    "AUDIO_INFO",
    "SAVE_LOG",
];

/// `module/config.conf` 当前全部键（按文件顺序）。
pub const KEYS: [&str; 10] = [
    "FREEZE_OPLUS",
    "FIX_AC3",
    "FIX_SPAT",
    "AC4_MC",
    "AC4_IMS",
    "AC4_TUNE",
    "HRIR",
    "ATMOS_GAME",
    "AUDIO_INFO",
    "SAVE_LOG",
];

/// `conf()`：只认 `0` / `1`，返回最后一个匹配值。
pub fn get(text: &str, key: &str) -> Option<String> {
    get_first_digit(text, key, b'0', b'1')
}

/// `conf_tune()`：认 `0`..`3`，返回最后一个匹配值（用于 AC4_TUNE 等档位键）。
pub fn get_tune(text: &str, key: &str) -> Option<String> {
    get_first_digit(text, key, b'0', b'3')
}

fn get_first_digit(text: &str, key: &str, low: u8, high: u8) -> Option<String> {
    let prefix = format!("{key}=");
    let mut found: Option<String> = None;
    for line in text.lines() {
        let bytes = line.as_bytes();
        if !bytes.starts_with(prefix.as_bytes()) {
            continue;
        }
        let Some(&first) = bytes.get(prefix.len()) else {
            continue;
        };
        if (low..=high).contains(&first) {
            found = Some((first as char).to_string());
        }
    }
    found
}

/// `conf()` 的布尔便利封装。
pub fn get_bool(text: &str, key: &str) -> Option<bool> {
    get(text, key).map(|v| v == "1")
}

/// 把 shell 语义读出的值桥接到 `dolby_common::config::DolbyConfig`（复用现有类型）。
pub fn to_common_config(text: &str) -> DolbyConfig {
    DolbyConfig {
        freeze_oplus: get_bool(text, "FREEZE_OPLUS").unwrap_or(false),
        fix_ac3: get_bool(text, "FIX_AC3").unwrap_or(false),
        fix_spat: get_bool(text, "FIX_SPAT").unwrap_or(false),
        ac4_mc: get_bool(text, "AC4_MC").unwrap_or(false),
        ac4_ims: get(text, "AC4_IMS")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0),
        ac4_tune: get_tune(text, "AC4_TUNE")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0),
        hrir: get_tune(text, "HRIR")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0),
    }
}

/// 与 `module/action.sh` 只读配置分支逐行等价的状态摘要（host/无设备运行态）。
///
/// `action.sh` 还读取 `getprop`、`/proc/1/mountinfo`、`cmp`、`sha256sum` 和若干日志；
/// 这些依赖真机运行态的部分不在本轮迁移范围，此处仅输出 config.conf 派生的行，
/// 无运行态时与 `grep`/`getprop` 为空的 shell 输出逐行一致。
pub fn status_summary(text: &str) -> String {
    let mut out = String::new();
    let conf = |k: &str| get(text, k).unwrap_or_default();

    // action.sh:34
    if conf("FREEZE_OPLUS") == "1" {
        out.push_str("音效中心：设置为停用\n");
    } else {
        out.push_str("音效中心：设置为不停用\n");
    }

    // action.sh:35（FIX_AC3=0 时为固定文案；否则取 player.log，无日志时为空）
    if conf("FIX_AC3") == "0" {
        out.push_str("AC3：设置为不修\n");
    } else {
        out.push_str("AC3：\n");
    }

    // action.sh:36-47（无 getprop/player.log 时 spat 为「不知道」）
    if conf("FIX_SPAT") == "0" {
        out.push_str("空间音频：设置为不管\n");
    } else {
        out.push_str("空间音频：不知道（后台小程序没在运行）；\n");
    }

    // action.sh:48-60（无 getprop 时 ac4mc 不等于 12/6）
    if conf("AC4_MC") == "0" {
        out.push_str("AC4：设置为一直双声道\n");
    } else if conf("FIX_SPAT") == "0" {
        out.push_str("AC4：一直双声道（要 FIX_SPAT=1 才会输出 7.1.4）\n");
    } else {
        out.push_str("AC4：本次开机没打开多声道（模块本次没生效，或开机脚本还没跑）\n");
    }

    // action.sh:71-73（无 getprop init.svc.mio-dolby-info 时）
    if conf("AUDIO_INFO") == "0" {
        out.push_str("音频信息：设置为不提供\n");
    } else {
        out.push_str("音频信息：后台小程序没在运行；\n");
    }

    // action.sh:84
    if conf("SAVE_LOG") == "0" {
        out.push_str("设置为不存\n");
    } else {
        out.push_str("（无记录）\n");
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conf_matches_sed_semantics() {
        let text = "# HRIR=1\nHRIR=2abc\nHRIR=9\nFREEZE_OPLUS=1\nFREEZE_OPLUS=0\nFIX_SPAT= 1\n";
        assert_eq!(get(text, "HRIR"), None);
        assert_eq!(get_tune(text, "HRIR"), Some("2".into()));
        assert_eq!(get(text, "FREEZE_OPLUS"), Some("0".into()));
        assert_eq!(get(text, "FIX_SPAT"), None);
        assert_eq!(get(text, "MISSING"), None);
    }

    #[test]
    fn to_common_config_reuses_shared_type() {
        let cfg = to_common_config(
            "# c\nFREEZE_OPLUS=1\nFIX_AC3=1\nFIX_SPAT=1\nAC4_MC=1\nAC4_IMS=1\nAC4_TUNE=3x\nHRIR=2\n",
        );
        assert!(cfg.freeze_oplus && cfg.fix_ac3 && cfg.fix_spat && cfg.ac4_mc);
        assert_eq!(cfg.ac4_ims, 1);
        assert_eq!(cfg.ac4_tune, 3);
        assert_eq!(cfg.hrir, 2);
    }
}
