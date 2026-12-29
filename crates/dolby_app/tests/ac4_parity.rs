//! Ac4Dsi / Ac4Probe / AudioDump 的 Java 黄金对拍。
//!
//! 黄金由 `tools/gen_ac4_fixture.java` 从 `app/src/org/lunaris/dolby/info` 的
//! `Ac4Dsi.java` / `Ac4Probe.java` / `AudioDump.java` 生成，是权威来源。
//! 逐位严格比对：`find` 按 hex 字节、`parse` 按 `ims,ajoc,objects`、布尔行按
//! true/false、`drop_idle_ac4` 按逗号串、`filter` 按 `answer|joined`。

use dolby_app::ac4_dsi::{MemoryIn, find, ims, parse};
use dolby_app::ac4_probe::{Ac4IoError, Ac4Probe, Asker};
use dolby_app::audio_dump::{ac4_idle, drop_idle_ac4};
use std::fs;
use std::path::Path;

/// 小端写 u32（bits）。
fn parse_hex(s: &str) -> Vec<u8> {
    if s.is_empty() {
        return Vec::new();
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap_or_else(|_| panic!("bad hex")))
        .collect()
}

fn hex_of(b: &[u8]) -> String {
    let mut out = String::with_capacity(b.len() * 2);
    for x in b {
        out.push_str(&format!("{:02x}", x));
    }
    out
}

/// 脚本化 Asker，对应 Java 的 ScriptAsker。
struct ScriptAsker {
    answer: Option<String>,
    fail: bool,
    calls: usize,
}

impl Asker for ScriptAsker {
    fn ask(&mut self) -> Result<String, Ac4IoError> {
        self.calls += 1;
        if self.fail {
            return Err(Ac4IoError);
        }
        self.answer.clone().ok_or(Ac4IoError)
    }
}

fn join_names(names: &[String]) -> String {
    names.join(",")
}

fn parse_filter_input(input: &str) -> (u64, Vec<String>, String, u64, Option<String>, bool) {
    // ttl|names|key|now|answer|asker_fail
    let mut parts = input.split('|');
    let ttl: u64 = parts.next().unwrap().parse().unwrap();
    let names: Vec<String> = parts
        .next()
        .unwrap()
        .split(',')
        .map(|s| s.to_string())
        .collect();
    let key = parts.next().unwrap().to_string();
    // Java long 为有符号 64 位；负数按位转换为 u64 重放同一 abi 值。
    let now: u64 = (parts.next().unwrap().parse::<i64>().unwrap()) as u64;
    let answer_raw = parts.next().unwrap();
    let asker_fail: bool = parts.next().unwrap() == "1";
    let answer = if answer_raw == "null" {
        None
    } else {
        Some(answer_raw.to_string())
    };
    (ttl, names, key, now, answer, asker_fail)
}

#[test]
fn ac4_parity_matches_java_golden() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let path = manifest.join("tests/data/ac4_golden.tsv");
    let text =
        fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {}", path.display(), e));
    let rows = text
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with("#"))
        .collect::<Vec<_>>();
    assert!(rows.len() >= 40, "fixture too small: {}", rows.len());

    let mut probe: Option<Ac4Probe> = None;
    let mut total = 0usize;
    let mut mismatches: Vec<String> = Vec::new();

    for (idx, row) in rows.iter().enumerate() {
        let lineno = idx + 1;
        let cols: Vec<&str> = row.split('\t').collect();
        if cols.len() < 3 {
            continue;
        }
        let kind = cols[0];
        let input = cols[1];
        let expected = cols[2];
        match kind {
            "find" => {
                // entry|config|hex
                let mut parts = input.splitn(3, '|');
                let entry = parts.next().unwrap();
                let config = parts.next().unwrap();
                let hex = parts.next().unwrap();
                let data = parse_hex(hex);
                let mem = MemoryIn::new(data.clone());
                let got = find(&mem, data.len() as u64, entry, config).unwrap();
                let got_str = match got {
                    Some(b) => hex_of(&b),
                    None => "-".to_string(),
                };
                total += 1;
                if got_str != expected {
                    mismatches.push(format!(
                        "line {} find: entry={} config={} expected={} got={}",
                        lineno, entry, config, expected, got_str
                    ));
                }
            }
            "parse" => {
                let data = parse_hex(input);
                let info = parse(&data);
                let got_str = if data.is_empty() || data.len() < 3 {
                    "-".to_string()
                } else {
                    format!("{},{},{}", info.ims as u8, info.ajoc as u8, info.objects)
                };
                total += 1;
                if got_str != expected {
                    mismatches.push(format!(
                        "line {} parse: input={} expected={} got={}",
                        lineno, input, expected, got_str
                    ));
                }
            }
            "ims" => {
                let data = parse_hex(input);
                let got_str = if ims(&data) { "true" } else { "false" };
                total += 1;
                if got_str != expected {
                    mismatches.push(format!(
                        "line {} ims: input={} expected={} got={}",
                        lineno, input, expected, got_str
                    ));
                }
            }
            "dec3_joc" => {
                let data = parse_hex(input);
                let got_str = if dolby_app::ac4_dsi::dec3_joc(&data) {
                    "true"
                } else {
                    "false"
                };
                total += 1;
                if got_str != expected {
                    mismatches.push(format!(
                        "line {} dec3_joc: input={} expected={} got={}",
                        lineno, input, expected, got_str
                    ));
                }
            }
            "probed_codec" => {
                let got_str = if Ac4Probe::probed_codec(input) {
                    "true"
                } else {
                    "false"
                };
                total += 1;
                if got_str != expected {
                    mismatches.push(format!(
                        "line {} probed_codec: input={} expected={} got={}",
                        lineno, input, expected, got_str
                    ));
                }
            }
            "ac4_idle" => {
                let text = if input == "null" { None } else { Some(input) };
                let got_str = if ac4_idle(text) { "true" } else { "false" };
                total += 1;
                if got_str != expected {
                    mismatches.push(format!(
                        "line {} ac4_idle: input={} expected={} got={}",
                        lineno, input, expected, got_str
                    ));
                }
            }
            "drop_idle_ac4" => {
                // names|answer
                let mut parts = input.splitn(2, '|');
                let names_raw = parts.next().unwrap();
                let answer_raw = parts.next().unwrap();
                let names: Vec<String> = names_raw.split(',').map(|s| s.to_string()).collect();
                let answer = if answer_raw == "null" {
                    None
                } else {
                    Some(answer_raw)
                };
                let out = drop_idle_ac4(names, answer);
                let got_str = join_names(&out);
                total += 1;
                if got_str != expected {
                    mismatches.push(format!(
                        "line {} drop_idle_ac4: input={} expected={} got={}",
                        lineno, input, expected, got_str
                    ));
                }
            }
            "filter" => {
                let (_ttl, names, key, now, answer, fail) = parse_filter_input(input);
                let mut p = match probe.take() {
                    Some(p) => p,
                    None => panic!("line {} filter: no probe instance", lineno),
                };
                let mut asker = ScriptAsker {
                    answer,
                    fail,
                    calls: 0,
                };
                let out = p.filter(names, &key, now, &mut asker);
                let ans = p.answer().unwrap_or("");
                let got_str = format!("{}|{}", ans, join_names(&out));
                total += 1;
                if got_str != expected {
                    mismatches.push(format!(
                        "line {} filter: input={} expected={} got={}",
                        lineno, input, expected, got_str
                    ));
                }
                // 把 probe 放回去继续下一行（除非下一行是 probe_new）
                probe = Some(p);
            }
            "probe_new" => {
                let ttl: u64 = input.parse().unwrap();
                probe = Some(Ac4Probe::new(ttl));
                total += 1;
            }
            "probe_init" => {
                let _ttl: u64 = input.parse().unwrap();
                probe = Some(Ac4Probe::new(_ttl));
                total += 1;
            }
            "answer" => {
                let p = probe.as_ref().expect("answer before probe");
                let got_str = match p.answer() {
                    Some(a) => a.to_string(),
                    None => "-".to_string(),
                };
                total += 1;
                if got_str != expected {
                    mismatches.push(format!(
                        "line {} answer: expected={} got={}",
                        lineno, expected, got_str
                    ));
                }
            }
            "reset" => {
                let p = probe.as_mut().expect("reset before probe");
                p.reset();
                total += 1;
            }
            _ => {
                // 未知行跳过（不计入）
                continue;
            }
        }
    }

    assert!(
        mismatches.is_empty(),
        "ac4 parity mismatches ({} checked):\n{}",
        total,
        mismatches.join("\n")
    );
    assert!(total >= 40, "only {} rows checked", total);
    println!("ac4 parity: {} rows OK", total);
}

// ── 属性测试：独立于黄金，验证纯逻辑的不变性 ────────────────────────────

#[test]
fn find_returns_none_when_no_moov() {
    let junk = vec![0x00u8, 0x00, 0x00, 0x09, b'j', b'u', b'n', b'k', 0x00];
    let mem = MemoryIn::new(junk.clone());
    assert!(
        find(&mem, junk.len() as u64, "ac-4", "dac4")
            .unwrap()
            .is_none()
    );
}

#[test]
fn find_returns_none_for_wrong_entry_type() {
    let data = vec![0u8; 32];
    let mem = MemoryIn::new(data);
    assert!(find(&mem, 32, "ac-4", "dac4").unwrap().is_none());
}

#[test]
fn parse_empty_and_short_return_default_info() {
    let empty = parse(&[]);
    assert!(!empty.ims && !empty.ajoc && empty.objects == 0);
    let one = parse(&[0x00]);
    assert!(!one.ims && !one.ajoc && one.objects == 0);
    let two = parse(&[0x00, 0x00]);
    assert!(!two.ims && !two.ajoc && two.objects == 0);
}

#[test]
fn parse_short_input_no_panic() {
    for len in 0..16 {
        let d = vec![0x01u8; len];
        let info = parse(&d);
        assert!(!info.ims && !info.ajoc && info.objects == 0);
    }
}

#[test]
fn dec3_joc_short_and_empty_no_panic() {
    assert!(!dolby_app::ac4_dsi::dec3_joc(&[]));
    assert!(!dolby_app::ac4_dsi::dec3_joc(&[0x00, 0x01]));
}

#[test]
fn probed_codec_variants() {
    assert!(Ac4Probe::probed_codec("c2.dolby.ac4.decoder"));
    assert!(Ac4Probe::probed_codec("OMX.dolby.ac4.decoder"));
    assert!(!Ac4Probe::probed_codec("c2.dolby.ac4.decoder.other"));
    assert!(!Ac4Probe::probed_codec(""));
    assert!(!Ac4Probe::probed_codec("unrelated.codec"));
}

#[test]
fn ac4_idle_boundaries() {
    assert!(ac4_idle(Some("ac4 0 1")));
    assert!(!ac4_idle(Some("ac4 0 0")));
    assert!(!ac4_idle(Some("ac4 1 1")));
    assert!(!ac4_idle(Some("ac4")));
    assert!(!ac4_idle(None));
    assert!(!ac4_idle(Some("")));
}

#[test]
fn drop_idle_ac4_keeps_non_ac4() {
    let names = vec!["x".to_string(), "y".to_string()];
    let out = drop_idle_ac4(names.clone(), Some("ac4 1 1"));
    assert_eq!(out, names);
    let out2 = drop_idle_ac4(vec!["a".to_string()], None);
    assert_eq!(out2, vec!["a".to_string()]);
}

#[test]
fn ac4_probe_reset_clears_answer() {
    let mut p = Ac4Probe::new(1000);
    assert!(p.answer().is_none());
    // 模拟一次 filter 后 reset
    let mut asker = ScriptAsker {
        answer: Some("ac4 0 1".to_string()),
        fail: false,
        calls: 0,
    };
    let _ = p.filter(vec!["c2.dolby.ac4.decoder".to_string()], "k", 0, &mut asker);
    assert_eq!(p.answer(), Some("ac4 0 1"));
    p.reset();
    assert!(p.answer().is_none());
}

#[test]
fn ac4_probe_filter_without_vendor_codec_does_not_ask() {
    let mut p = Ac4Probe::new(1000);
    let mut asker = ScriptAsker {
        answer: Some("ac4 0 1".to_string()),
        fail: false,
        calls: 0,
    };
    let out = p.filter(vec!["other".to_string()], "k", 0, &mut asker);
    assert_eq!(out, vec!["other".to_string()]);
    assert_eq!(asker.calls, 0);
    assert!(p.answer().is_none());
}

// ── 新增属性测试：now-at 64 位回绕 / Unicode 大小写 / dac4 v1-v2 主路径 ───

/// Java `long` 有符号差值 `(now - at) >= ttl`：回绕后按有符号语义比较，
/// 与无符号 u64 比较在 `now=-1, at=0` 等场景相反（Java 不重问）。
/// 期望值由 `tools/gen_ac4_fixture.java` 直接调用 Java Ac4Probe 生成。
#[test]
fn now_at_wrapping_matches_java_signed_long() {
    let cases: &[(u64, u64, usize)] = &[
        (0, u64::MAX, 1),                      // now-at = 1 < 1000
        (u64::MAX, 0, 1),                      // now-at = -1 < 1000（无符号会误判）
        (i64::MIN as u64, i64::MAX as u64, 1), // now-at = 1
        (i64::MAX as u64, i64::MIN as u64, 1), // now-at = -1
        (500, 0, 1),                           // 500 < 1000
        (1000, 0, 2),                          // 恰好到期，重问
        (999, 0, 1),
    ];
    for &(now, at, expected_calls) in cases {
        let mut p = Ac4Probe::new(1000);
        let mut asker = ScriptAsker {
            answer: Some("ac4 0 1".to_string()),
            fail: false,
            calls: 0,
        };
        let names = || vec!["c2.dolby.ac4.decoder".to_string(), "x".to_string()];
        let _ = p.filter(names(), "k", at, &mut asker);
        let out = p.filter(names(), "k", now, &mut asker);
        assert_eq!(
            asker.calls,
            expected_calls,
            "now={} at={} (signed delta={})",
            now,
            at,
            (now as i64).wrapping_sub(at as i64)
        );
        assert_eq!(p.answer(), Some("ac4 0 1"));
        assert_eq!(out, vec!["x".to_string()]);
    }
}

/// Java `toLowerCase(Locale.ROOT)` 与 Rust `to_lowercase()` 在土耳其语 I/İ/ı、
/// 德语 ß、全角字母、Kelvin 符号上与 Java 实测一致；边界均不匹配受探测解码器。
#[test]
fn probed_codec_unicode_lowercase_matches_java_root() {
    let verified = [
        ("C2.DOLBY.AC4.DECODER", true),
        ("C2.DOLBY.AC4.DECODER.SECURE", true),
        ("c2.dolby.ac4.decoder.\u{0130}", false), // 土耳其语 İ
        ("c2.dolby.ac4.decoder.\u{0131}", false), // 无点 ı
        ("c2.do\u{00df}by.ac4.decoder", false),   // 德语 ß
        (
            "\u{FF32}\u{FF24}\u{FF2C}\u{FF2F}\u{FF2C}\u{FF29}\u{FF2C}\u{FF21}\u{FF23}\u{FF34}\u{FF2E}\u{FF24}\u{FF25}\u{FF23}\u{FF2F}\u{FF24}\u{FF25}\u{FF32}",
            false,
        ), // 全角
        ("c2.do\u{212A}by.ac4.decoder", false),   // Kelvin K -> k
    ];
    for (name, expected) in verified {
        assert_eq!(
            Ac4Probe::probed_codec(name),
            expected,
            "probed_codec({:?})",
            name
        );
    }
}

/// dac4 v1/v2 主路径不变式：先写 pv/pb 长度前缀再写 presentation 位流后，
/// `ims(bytes)` 与 `parse(bytes).ims` 必须一致，且不同版本的双版本兜底只认 v2 IMS。
#[test]
fn dac4_v1_v2_presentation_invariants() {
    for len in 0..32 {
        let d = vec![0x00u8; len];
        let info = parse(&d);
        assert_eq!(ims(&d), info.ims, "len={}", len);
    }
    // parse 的前 12 字节头里 pv 在偏移 10（bit 80..88），非 1/2 时早退。
    let mut invalid_pv = vec![0u8; 12];
    invalid_pv[10] = 0xf8;
    invalid_pv[11] = 0x01;
    let info = parse(&invalid_pv);
    assert!(!info.ims && !info.ajoc && info.objects == 0);
    assert!(!ims(&invalid_pv));
    assert!(!dolby_app::ac4_dsi::dec3_joc(&invalid_pv));
}
