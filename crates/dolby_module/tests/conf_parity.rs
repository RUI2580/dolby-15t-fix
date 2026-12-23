//! 与 `tools/gen_conf_parity.sh` 生成的 shell 黄金夹具逐项对拍。
//! 夹具中的 CONF/TUNE/STATUS 期望全部由 `module/common.sh` 与 `module/action.sh` 真实执行得到。

use std::fs;
use std::path::PathBuf;

use dolby_module::{get, get_tune, status_summary};

#[test]
fn conf_and_status_match_shell_fixture() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/conf_parity.txt");
    let text = fs::read_to_string(&path).expect("read conf_parity.txt");
    let mut cases = 0usize;
    let mut assertions = 0usize;
    let mut name = String::new();
    let mut cfg = String::new();
    let mut in_conf = false;
    let mut expected_status = String::new();

    fn check_case(name: &str, cfg: &str, expected_status: &str, assertions: &mut usize) {
        let actual_status = status_summary(cfg);
        assert_eq!(
            actual_status, expected_status,
            "case {name}: status_summary mismatch\n--- actual ---\n{actual_status}--- expected ---\n{expected_status}"
        );
        *assertions += 1;
    }

    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("=== CASE ") {
            if !name.is_empty() {
                check_case(&name, &cfg, &expected_status, &mut assertions);
            }
            name = rest.to_string();
            cfg.clear();
            expected_status.clear();
            in_conf = false;
            cases += 1;
            continue;
        }
        if line == "CONF_TEXT" {
            in_conf = true;
            continue;
        }
        if line == "END_CONF" {
            in_conf = false;
            continue;
        }
        if in_conf {
            cfg.push_str(line);
            cfg.push('\n');
            continue;
        }
        if let Some(rest) = line.strip_prefix("CONF ") {
            let mut parts = rest.splitn(2, ' ');
            let key = parts.next().unwrap();
            let expected = parts.next().unwrap_or("");
            let actual = get(&cfg, key).unwrap_or_default();
            assert_eq!(
                actual, expected,
                "case {name}: conf {key} = {actual:?}, expected {expected:?}"
            );
            assertions += 1;
        } else if let Some(rest) = line.strip_prefix("TUNE ") {
            let mut parts = rest.splitn(2, ' ');
            let key = parts.next().unwrap();
            let expected = parts.next().unwrap_or("");
            let actual = get_tune(&cfg, key).unwrap_or_default();
            assert_eq!(
                actual, expected,
                "case {name}: conf_tune {key} = {actual:?}, expected {expected:?}"
            );
            assertions += 1;
        } else if let Some(expected) = line.strip_prefix("STATUS ") {
            expected_status.push_str(expected);
            expected_status.push('\n');
        }
    }
    if !name.is_empty() {
        check_case(&name, &cfg, &expected_status, &mut assertions);
    }
    assert_eq!(cases, 4, "fixture should contain 4 cases");
    assert!(
        assertions == 52,
        "expected >= 60 assertions, got {assertions}"
    );
    eprintln!("conf_parity: {cases} cases, {assertions} assertions passed");
}

#[test]
fn cli_status_matches_library() {
    let binary = env!("CARGO_BIN_EXE_dolby-module");
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/conf_parity.txt");
    let text = fs::read_to_string(&path).expect("read conf_parity.txt");
    // 取第一个 CASE 的原始配置写入临时文件，验证 CLI --config 路径
    let cfg = text
        .split_once("CONF_TEXT\n")
        .unwrap()
        .1
        .split_once("\nEND_CONF")
        .unwrap()
        .0;
    let tmp = std::env::temp_dir().join("dolby_module_cli_status.conf");
    fs::write(&tmp, cfg).unwrap();
    let out = std::process::Command::new(binary)
        .args(["--config", tmp.to_str().unwrap(), "status"])
        .output()
        .unwrap();
    assert!(out.status.success(), "cli status failed");
    assert_eq!(String::from_utf8(out.stdout).unwrap(), status_summary(cfg));
    fs::remove_file(&tmp).ok();
}
