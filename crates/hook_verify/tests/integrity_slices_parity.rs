//! A 段切片 fixture 门禁测试（2H-7-12-6）。
//!
//! A 段的 29 项检查原本要读 Dolby 私有库的整段字节，没有私有库就只能 Skipped，
//! 于是 CI 上一直是「绿色空跑」。本测试用 `tests/data/integrity_slices.txt`
//! （由 `tools/gen_integrity_fixture.py` 从真库抽取的字节窗口）跑**同一个**
//! `run_integrity_with`，让没有私有库的 CI 也能真跑全部 29 项。
//!
//! 该测试**不做任何跳过**：fixture 缺失、解析失败或任一项检查不过都会直接失败，
//! 这就是防「绿的但没跑」的红灯机制。fixture 的自洽性（差异集合与窗口字节一致）
//! 由 `SlicedBytes::parse` 在构造时校验。

use hook_verify::slice::{SlicedBytes, Side};
use hook_verify::runner::{RunOutcome, run_integrity_with};

const FIXTURE: &str = include_str!("data/integrity_slices.txt");

/// A 段检查项数：13 条静态检查 + 2 处循环各 8 项（入口槽 branch_to 8 + 入口槽反汇编 8）。
const A_CHECK_COUNT: usize = 29;

/// 切片门禁：用入库 fixture 真跑 A 段 29 项。
#[test]
fn integrity_slices_parity_runs_all_a_segment_checks() {
    let fixture = SlicedBytes::parse(FIXTURE).unwrap_or_else(|e| panic!("fixture 解析失败: {e}"));

    let hook = fixture.hook();
    let lib = fixture.source(Side::Lib);
    let orig = fixture.source(Side::Orig);

    let outcome = run_integrity_with(hook, &lib, &orig)
        .unwrap_or_else(|e| panic!("A 段模拟执行失败: {e}"));

    let checks = match outcome {
        RunOutcome::Passed(checks) => checks,
        RunOutcome::Skipped(reason) => {
            panic!("A 段被跳过（红灯）：{reason}");
        }
        RunOutcome::Failed(checks) => {
            let bad: Vec<String> = checks
                .iter()
                .filter(|c| !c.passed)
                .map(|c| format!("{}: {}", c.name, c.detail))
                .collect();
            panic!("A 段存在失败项：{bad:?}");
        }
    };

    assert_eq!(
        checks.len(),
        A_CHECK_COUNT,
        "A 段检查项数应为 {A_CHECK_COUNT}，实际 {}",
        checks.len()
    );
    let bad: Vec<&str> = checks
        .iter()
        .filter(|c| !c.passed)
        .map(|c| c.name.as_str())
        .collect();
    assert!(bad.is_empty(), "A 段存在失败项：{bad:?}");

    // 用 stderr 输出（cargo 会捕获通过测试的 stdout），让 CI 日志直接可见。
    eprintln!("integrity: {} checks passed", checks.len());
}

/// 负例：删掉一个窗口，fixture 必须自洽失败（而不是被悄悄跳过或算通过）。
#[test]
fn integrity_slices_missing_window_is_rejected() {
    let mut text = FIXTURE.to_string();
    // 去掉第一个真实 window 行（注意不能匹配注释里的 “window 行” 字样），
    // 使其不再覆盖某个记录的差异地址。
    let mut offset = 0usize;
    let mut line_start = None;
    for line in text.lines() {
        if line.starts_with("window ") {
            line_start = Some(offset);
            break;
        }
        offset += line.len() + 1;
    }
    let line_start = line_start.expect("fixture 里没有 window 行");
    let end = line_start
        + text[line_start..]
            .find('\n')
            .unwrap_or(text.len() - line_start)
        + 1;
    text.replace_range(line_start..end, "");

    let err = SlicedBytes::parse(&text)
        .err()
        .unwrap_or_else(|| panic!("删掉窗口后 fixture 仍被接受，红灯未生效"));
    assert!(
        err.contains("自洽检查失败"),
        "期望自洽检查失败，实际：{err}"
    );
}
