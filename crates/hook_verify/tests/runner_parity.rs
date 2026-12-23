//! runner B 段对拍测试：CI 有 NDK 时走 `load::load` 反汇编 `hook_ac4.bin`（端到端 load+run），
//! 本机无 NDK 时用黄金反汇编 fixture（tests/data/load_hook_ac4.txt）重建 `Code` 作为 fallback；
//! 调用 `run_functional_with_code` 运行 B 段全部 check，渲染为 TSV，
//! 与 Python 生成的黄金 fixture（tests/data/runner_ac4_func.txt）逐行比对 1526 项。

use hook_verify::a64sim::Code;
use hook_verify::load::load;
use hook_verify::runner::{render_tsv, run_functional_with_code};
use std::collections::HashMap;
use std::path::Path;

const AT: u64 = 0x2e25c0;

const LOAD_FIXTURE: &str = include_str!("data/load_hook_ac4.txt");
const FUNC_FIXTURE: &str = include_str!("data/runner_ac4_func.txt");

/// 解析 load fixture：每行 `0xADDR\top\toperand`，构造 `Code = BTreeMap<u64,(String,String)>`。
fn parse_code(text: &str) -> Code {
    let mut code: Code = HashMap::new();
    for line in text.lines() {
        let line = line.trim_end_matches(['\r']);
        if line.trim().is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.splitn(3, '\t').collect();
        if parts.len() != 3 {
            panic!("无法解析行: {line:?}");
        }
        let addr: u64 = u64::from_str_radix(parts[0].trim_start_matches("0x"), 16)
            .unwrap_or_else(|e| panic!("地址 {} 解析失败: {e}", parts[0]));
        let op = parts[1].trim();
        let operand = parts[2].trim();
        code.insert(addr, (op.to_string(), operand.to_string()));
    }
    assert!(!code.is_empty(), "load fixture 解析后为空");
    code
}

#[test]
fn runner_parity_matches_fixture() {
    let code = parse_code(LOAD_FIXTURE);
    assert_eq!(
        code.len(),
        1511,
        "load fixture 应为 1511 行，实际 {}",
        code.len()
    );

    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let hook_path = manifest.join("../..").join("patch/out/hook_ac4.bin");
    let hook = std::fs::read(&hook_path)
        .unwrap_or_else(|e| panic!("读 {} 失败: {e}", hook_path.display()));

    let has_ndk = std::env::var("NDK_BIN").is_ok()
        || std::env::var("ANDROID_NDK_HOME").is_ok()
        || std::env::var("ANDROID_NDK_ROOT").is_ok();
    let code: Code = if has_ndk {
        // CI 有 NDK：与 load_parity 一致，复刻 STR 截断后走真正的 load::load。
        let markers = [
            b"debug.mio.dolby.".as_ref(),
            b"DolbyFix".as_ref(),
            b"AC4 multichannel".as_ref(),
        ];
        let str_pos = markers
            .iter()
            .map(|m| {
                hook.windows(m.len())
                    .position(|w| w == *m)
                    .expect("找不到 marker")
            })
            .min()
            .expect("无 marker")
            & !3;
        load(&hook[..str_pos], AT)
            .unwrap_or_else(|e| panic!("load() 失败: {e}"))
            .into_iter()
            .collect::<Code>()
    } else {
        eprintln!("skip: no NDK, using predecoded fixture");
        code
    };

    let outcome = run_functional_with_code(&code, &hook);
    let rendered = render_tsv(&outcome);

    let expected_lines: Vec<&str> = FUNC_FIXTURE.lines().collect();
    let got_lines: Vec<&str> = rendered.lines().collect();

    for (i, (got, exp)) in got_lines.iter().zip(expected_lines.iter()).enumerate() {
        assert_eq!(got, exp, "第 {i} 行不一致：\n  期望: {exp}\n  实际: {got}");
    }

    assert_eq!(
        got_lines.len(),
        expected_lines.len(),
        "条目数 {} != fixture 行数 {}；fixture 后续行: {:?}；Rust 末尾行: {:?}",
        got_lines.len(),
        expected_lines.len(),
        &expected_lines[got_lines.len()..(got_lines.len() + 10).min(expected_lines.len())],
        &got_lines[got_lines.len().saturating_sub(5)..],
    );
}
