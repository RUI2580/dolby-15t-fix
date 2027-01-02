#!/usr/bin/env python3
"""生成 hook_verify A 段切片 fixture。

用途
----
A 段的 29 项检查要读 Dolby 私有库 `libcodec2_soft_ac4dec_dolby.so` 的少量字节。
整库（3.6 MB 私有资产）不能入库，因此把「A 段断言真正读到的字节窗口」抽出来，
写成可入库的文本 `crates/hook_verify/tests/data/integrity_slices.txt`，
让没有私有库的环境（CI）也能**真跑** A 段，而不是静默跳过。

输入（都在本机，gitignore 之下，不入库）
----
    _realdevice_evidence/hook_verify_assets/libcodec2_soft_ac4dec_dolby.patched.so   （LIB）
    _realdevice_evidence/hook_verify_assets/libcodec2_soft_ac4dec_dolby.orig.so      （ORIG）
    patch/out/hook_ac4.bin                                                              （HOOK）

输出
----
    crates/hook_verify/tests/data/integrity_slices.txt

用法
----
    python3 tools/gen_integrity_fixture.py [--check]

    --check 只校验现有 fixture 与当前真库一致，不写文件。

生成器自带三道断言，源库一旦变动就失败，不会悄悄产出一份错位的 fixture：
  1. LIB/ORIG 长度一致；
  2. 真库全文件差异集合（补丁代码区外、4 字节对齐）恰好等于期望的 21 个地址；
  3. 窗口内 LIB/ORIG 字节差集与记录的差异集合自洽（由 Rust 侧再校验一次）。
"""

from __future__ import annotations

import argparse
import hashlib
import pathlib
import sys

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent
ASSETS = ROOT / "_realdevice_evidence" / "hook_verify_assets"
LIB_PATH = ASSETS / "libcodec2_soft_ac4dec_dolby.patched.so"
ORIG_PATH = ASSETS / "libcodec2_soft_ac4dec_dolby.orig.so"
HOOK_PATH = ROOT / "patch" / "out" / "hook_ac4.bin"
OUT_PATH = ROOT / "crates" / "hook_verify" / "tests" / "data" / "integrity_slices.txt"

AT = 0x2E25C0

# A 段期望的 21 个「允许改动」地址：14 个固定地址 + 7 个 CLIENT 指针表地址。
# 与 crates/hook_verify/src/runner.rs 的 expected 列表和 A_CLIENT 一致。
EXPECTED_DIFF = sorted(
    [
        0x140, 0x148, 0x2CF234, 0x2CF3CC, 0x2CF4F0, 0x2CFEEC, 0x2D017C, 0x2D04E0,
        0x2D0AF8, 0x2D0DD8, 0x2D0E30, 0x2D24F8, 0x2D2514, 0x2D4578,
        0x2CF548, 0x2CF684, 0x2CFA08, 0x2CF728, 0x2CF72C, 0x2CF738, 0x2CF7B4,
    ]
)

# A 段检查读到的、但不一定在差异集合里的额外区间。
# 每一项都对应 crates/hook_verify/src/runner.rs 里的一条检查。
EXTRA_RANGES = [
    (0x140, 0x148),          # 代码段大小（Rust 只读 0x140 一个 4 字节字）
    (0x157318, 0x157324),    # 原来的输出方式表（TABLE + 0..3）
    (0x2D0E0C, 0x2D0E34),    # 节目种类模拟窗口（kind_of 的输入）
    (0x2D0E34, 0x2D0E68),    # 「只改了 0x2d0e30」的比对区间
    (0x2D0F94, 0x2D0F9C),    # 后面只按零 / 非零用
    (0x2D2508, 0x2D2518),    # 0x2d2514 原来是调虚表 0x98（4 个字）
]

HEADER = """# hook_verify A 段切片 fixture —— 由 tools/gen_integrity_fixture.py 生成，请勿手改
# 用途：在没有 Dolby 私有库的环境（CI）里真跑 A 段检查。
# 覆盖：只含 A 段断言实际读取的字节窗口，不含整库字节（不外泄私有库全量）。
# diff 行是真库全文件的完整差异集合（补丁代码区外）；window 行是 A 段读到的字节窗口。
"""


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def diff_addresses(lib: bytes, orig: bytes, region_start: int, region_end: int) -> list[int]:
    """真库全文件的差异地址集合（4 字节对齐），排除补丁代码区，与 A 段同口径。"""
    out: set[int] = set()
    for i in range(min(len(lib), len(orig))):
        if lib[i] != orig[i]:
            w = i & ~3
            if not (region_start <= w < region_end):
                out.add(w)
    return sorted(out)


def build_windows(lib: bytes, orig: bytes, hook_len: int) -> list[tuple[int, int]]:
    """窗口列表：覆盖所有差异地址 + 所有额外读取区间，重叠区间合并。"""
    spans: list[tuple[int, int]] = []
    diff = diff_addresses(lib, orig, AT, AT + hook_len)
    if diff != EXPECTED_DIFF:
        raise SystemExit(
            "真库差异集合与期望的 21 个地址不一致：\n"
            f"  期望 {len(EXPECTED_DIFF)} 个，实际 {len(diff)} 个\n"
            f"  多出 {[hex(a) for a in sorted(set(diff) - set(EXPECTED_DIFF))]}\n"
            f"  缺少 {[hex(a) for a in sorted(set(EXPECTED_DIFF) - set(diff))]}"
        )
    for a in diff:
        spans.append((a, a + 4))
    spans.extend(EXTRA_RANGES)
    spans.sort()
    merged: list[tuple[int, int]] = []
    for s, e in spans:
        if merged and s <= merged[-1][1]:
            merged[-1] = (merged[-1][0], max(merged[-1][1], e))
        else:
            merged.append((s, e))
    return merged


def render(lib: bytes, orig: bytes, hook: bytes, windows: list[tuple[int, int]]) -> str:
    out = [HEADER.rstrip("\n")]
    out.append(f"lib-size {len(lib)}")
    out.append(f"orig-size {len(orig)}")
    out.append(f"lib-sha256 {sha256(lib)}")
    out.append(f"orig-sha256 {sha256(orig)}")
    out.append(f"hook-sha256 {sha256(hook)}")
    out.append(f"hook-size {len(hook)}")
    # HOOK 字节直接内嵌：A 段门禁与 CI 重建的 patch/out/hook_ac4.bin 解耦，
    # 验证的是真机上打过补丁的那份 HOOK，不受 CI 重编译字节漂移影响。
    out.append(f"hook {len(hook)} {hook.hex()}")
    for a in diff_addresses(lib, orig, AT, AT + len(hook)):
        out.append(f"diff 0x{a:x}")
    out.append(f"window-count {len(windows)}")
    for s, e in windows:
        out.append(
            f"window 0x{s:x} {e - s} {lib[s:e].hex()} {orig[s:e].hex()}"
        )
    return "\n".join(out) + "\n"


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument(
        "--check",
        action="store_true",
        help="只校验现有 fixture 与当前真库一致，不写文件",
    )
    args = ap.parse_args()

    for p in (LIB_PATH, ORIG_PATH, HOOK_PATH):
        if not p.exists():
            print(f"缺少输入：{p}", file=sys.stderr)
            print("（私有库资产只在有真机证据的本机存在）", file=sys.stderr)
            return 2

    lib = LIB_PATH.read_bytes()
    orig = ORIG_PATH.read_bytes()
    hook = HOOK_PATH.read_bytes()
    if len(lib) != len(orig):
        raise SystemExit(f"LIB/ORIG 长度不一致：{len(lib)} vs {len(orig)}")

    windows = build_windows(lib, orig, len(hook))
    text = render(lib, orig, hook, windows)

    if args.check:
        if not OUT_PATH.exists():
            print(f"fixture 不存在：{OUT_PATH}", file=sys.stderr)
            return 1
        cur = OUT_PATH.read_text(encoding="utf-8")
        if cur != text:
            print("fixture 与当前真库不一致，请重新生成", file=sys.stderr)
            return 1
        print(f"fixture 与真库一致（{len(windows)} 个窗口）")
        return 0

    OUT_PATH.parent.mkdir(parents=True, exist_ok=True)
    OUT_PATH.write_text(text, encoding="utf-8", newline="\n")
    total = sum(e - s for s, e in windows)
    print(
        f"已写入 {OUT_PATH.relative_to(ROOT)}：{len(windows)} 个窗口 / "
        f"{total} 字节窗口内容（文件 {len(text.encode('utf-8'))} 字节）"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
