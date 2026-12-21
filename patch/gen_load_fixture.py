# 生成 load() 黄金 fixture：把 patch/out/hook_ac4.bin 反汇编成 opcode 文本，供 Rust load_parity 对拍。
# 复刻 run_hook_ac4.py 的截断与基址（AT=0x2e25c0），每行输出 TSV：addr\top\tar。
# 用法：python3 patch/gen_load_fixture.py
# 需要 NDK（llvm-objcopy / llvm-objdump）在 PATH 或 NDK_BIN 环境变量。
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

try:
    from a64sim import load
except Exception as e:
    print('import a64sim.load 失败:', e, file=sys.stderr)
    sys.exit(1)

HOOK = open(os.path.join(HERE, 'out', 'hook_ac4.bin'), 'rb').read()

# 复刻 run_hook_ac4.py:23-24 的截断逻辑。
try:
    STR = min(HOOK.index(t) for t in (b'debug.mio.dolby.', b'DolbyFix', b'AC4 multichannel')) & ~3
except ValueError as e:
    print('找不到 marker，无法截断 hook_ac4.bin:', e, file=sys.stderr)
    sys.exit(1)

AT = 0x2e25c0
try:
    CODE = load(HOOK[:STR], AT)
except Exception as e:
    print('load() 失败:', e, file=sys.stderr)
    sys.exit(1)

# TSV：addr(hex)\top\tar（ar 为空写空字段）。按 addr 升序。
out_dir = os.path.join(HERE, os.pardir, 'crates', 'hook_verify', 'tests', 'data')
out_path = os.path.join(out_dir, 'load_hook_ac4.txt')
os.makedirs(out_dir, exist_ok=True)
with open(out_path, 'w') as f:
    for addr in sorted(CODE):
        op, ar = CODE[addr]
        f.write(f'{addr:#x}\t{op}\t{ar}\n')

print('fixture 行数:', len(CODE))
print('输出:', os.path.abspath(out_path))
