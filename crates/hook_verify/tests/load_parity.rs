//! load() 对拍测试：用 Rust load() 反汇编 patch/out/hook_ac4.bin，
//! 与 Python 生成的黄金 fixture（tests/data/load_hook_ac4.txt）逐行比对。
//! 无 NDK 环境时跳过（CI 上 NDK_BIN 已注入，会真跑）。

use hook_verify::load::load;
use std::path::Path;

const AT: u64 = 0x2e25c0;
const FIXTURE: &str = include_str!("data/load_hook_ac4.txt");

#[test]
fn load_parity_matches_fixture() {
    let has_ndk = std::env::var("NDK_BIN").is_ok()
        || std::env::var("ANDROID_NDK_HOME").is_ok()
        || std::env::var("ANDROID_NDK_ROOT").is_ok();
    if !has_ndk {
        eprintln!(
            "skip: 无 NDK 环境（NDK_BIN/ANDROID_NDK_HOME/ANDROID_NDK_ROOT），load_parity 未运行"
        );
        return;
    }

    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let hook_path = manifest.join("../..").join("patch/out/hook_ac4.bin");
    let hook = std::fs::read(&hook_path)
        .unwrap_or_else(|e| panic!("读 {} 失败: {e}", hook_path.display()));

    // 复刻 gen_load_fixture.py 的截断：取三个 marker 的最小位置，对齐 4 字节。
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

    let code = load(&hook[..str_pos], AT).unwrap_or_else(|e| panic!("load() 失败: {e}"));

    let expected_lines: Vec<&str> = FIXTURE.lines().collect();
    assert_eq!(
        code.len(),
        expected_lines.len(),
        "条目数 {} != fixture 行数 {}",
        code.len(),
        expected_lines.len()
    );

    let mut idx = 0;
    for (addr, (op, ar)) in &code {
        let line = expected_lines[idx];
        idx += 1;
        let parts: Vec<&str> = line.splitn(3, '\t').collect();
        assert_eq!(parts.len(), 3, "fixture 行格式错误: {line}");
        let exp_addr = u64::from_str_radix(parts[0].trim_start_matches("0x"), 16)
            .unwrap_or_else(|e| panic!("地址解析失败 {}: {e}", parts[0]));
        assert_eq!(
            exp_addr, *addr,
            "地址不一致：fixture {:#x} vs load {:#x}",
            exp_addr, *addr
        );
        assert_eq!(
            parts[1], op,
            "地址 {:#x} 指令不一致：期望 {} 实际 {}",
            addr, parts[1], op
        );
        assert_eq!(
            parts[2], ar,
            "地址 {:#x} 参数不一致：期望 {} 实际 {}",
            addr, parts[2], ar
        );
    }
    assert_eq!(idx, expected_lines.len(), "fixture 有未比对的行");
}
