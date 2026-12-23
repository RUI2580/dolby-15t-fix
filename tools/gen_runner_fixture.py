# 生成 runner B 段 TSV fixture：复刻 patch/run_hook_ac4.py 的 B 段（行 93–905）全部 check。
# 不依赖 NDK：用已固化的 tests/data/load_hook_ac4.txt 重建 CODE，绕开 load()。
# 用法：python gen_runner_fixture.py
import math
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
sys.path.insert(0, os.path.join(ROOT, 'patch'))

import a64sim  # noqa: E402


def load_from_fixture(raw, start):
    """从 load_hook_ac4.txt 重建 {地址: (指令, 参数)}，绕开 NDK llvm-objdump。"""
    code = {}
    fixture = os.path.join(
        HERE, '..', 'crates', 'hook_verify', 'tests', 'data', 'load_hook_ac4.txt'
    )
    with open(fixture, encoding='utf-8') as f:
        for line in f:
            line = line.rstrip('\n')
            if not line:
                continue
            a, op, ar = line.split('\t')
            code[int(a, 16)] = (op, ar)
    return code


a64sim.load = load_from_fixture

HOOK = open(os.path.join(ROOT, 'patch', 'out', 'hook_ac4.bin'), 'rb').read()
STR = min(HOOK.index(t) for t in (b'debug.mio.dolby.', b'DolbyFix', b'AC4 multichannel')) & ~3
CODE = load_from_fixture(HOOK[:STR], 0x2e25c0)

ns = dict(
    a64sim=a64sim, Cpu=a64sim.Cpu, RET=a64sim.RET, M64=a64sim.M64,
    AT=0x2e25c0, QMEM=0x2dc6c0, LOG=0x2dc550, PROP=0x2e2580,
    DEC=0x2dc730, OAMD=0x234164, PROCOUT=0x2cf680, MEMCPY=0x2dcf00, MEMSET=0x2dcf10,
    CTX_SZ=170144, CTX_OUT=116624, TABLE=0x157318,
    HOOK=HOOK, CODE=CODE, covered=set(), fails=0, total=0,
    LOGARGS=[], _TSV=[], math=math,
)

src = open(os.path.join(ROOT, 'patch', 'run_hook_ac4.py'), encoding='utf-8').read()
lines = src.split('\n')
# 行 31–47（0-indexed 30..47）：check/word/branch_to 完整定义，B 段需要。
# 行 93–905（0-indexed 92..904）：B 段 make/run/... 与全部 check 调用。
# 跳过 A 段 check 调用（行 50–69）与 kind_of（行 74–90），它们依赖 ORIG/LIB，B 段不用。
body = '\n'.join(lines[30:48] + lines[92:905])
# 把 check 的 print 换成 TSV 收集。
body = body.replace(
    "print('通过' if good else '失败', name, '' if good else detail)",
    "_TSV.append((name, bool(good), detail))",
)
exec(compile(body, 'run_hook_ac4_b', 'exec'), ns)

out = os.path.join(ROOT, 'crates', 'hook_verify', 'tests', 'data', 'runner_ac4_func.txt')
with open(out, 'w', encoding='utf-8') as f:
    for name, good, detail in ns['_TSV']:
        f.write(f"{name}\t{good}\t{detail}\n")
print('wrote', out, len(ns['_TSV']), 'checks; fails=', ns['fails'], 'total=', ns['total'])
