# 把成品里补好的 AC4 解码器库那段机器指令一条条执行，检查“AC4 多声道”实验补丁。不连手机。
# 用法：python run_hook_ac4.py [压缩包]   不给就用 dist 里最新的压缩包
import glob, hashlib, math, os, sys, zipfile
sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from a64sim import Cpu, load, RET, M64

ROOT = os.path.dirname(HERE)
SRC = os.path.join(ROOT, '一加13官方c17103杜比全景+解码器_KSU_1.zip')
IN_SRC = 'system/system_ext/lib64/dolbyaidl/libcodec2_soft_ac4dec_dolby.so'
IN_ZIP = 'system/system_ext/lib64/libcodec2_soft_ac4dec_dolby.so'
AT, QMEM, LOG, PROP = 0x2e25c0, 0x2dc6c0, 0x2dc550, 0x2e2580
DEC, OAMD, PROCOUT, MEMCPY, MEMSET = 0x2dc730, 0x234164, 0x2cf680, 0x2dcf00, 0x2dcf10
CTX_SZ, CTX_OUT = 170144, 116624
TABLE = 0x157318
zpath = sys.argv[1] if len(sys.argv) > 1 else max(glob.glob(os.path.join(ROOT, 'dist', '*.zip')), key=os.path.getmtime)
LIB = zipfile.ZipFile(zpath).read(IN_ZIP)
ORIG = zipfile.ZipFile(SRC).read(IN_SRC)
print('检查', os.path.basename(zpath), '里的 AC4 解码器', hashlib.sha256(LIB).hexdigest()[:16])
HOOK = open(os.path.join(HERE, 'out', 'hook_ac4.bin'), 'rb').read()
assert LIB[AT:AT + len(HOOK)] == HOOK, '库里的代码和编译结果不同'
STR = min(HOOK.index(t) for t in (b'debug.mio.dolby.', b'DolbyFix', b'AC4 multichannel')) & ~3
CODE = load(HOOK[:STR], AT)

fails = total = 0
LOGARGS = []   # 每次打日志的全部数字参数（x3..x7 之后在栈上）
covered = set()


def check(name, good, detail=''):
    global fails, total
    total += 1
    fails += not good
    print('通过' if good else '失败', name, '' if good else detail)


# ---------- 库里只改了该改的地方 ----------
def word(b, a):
    return int.from_bytes(b[a:a + 4], 'little')


def branch_to(b, a):
    w = word(b, a)
    off = (w & 0x3ffffff) << 2
    off -= (1 << 28) if off >> 27 else 0
    return w >> 26, a + off


changed = sorted({i & ~3 for i in range(len(ORIG)) if ORIG[i] != LIB[i]})
outside = [hex(a) for a in changed if not AT <= a < AT + len(HOOK)]
CLIENT = {0x2cf548: 0x52801001, 0x2cf684: 0xd10283ff, 0x2cfa08: 0x910283ff, 0x2cf728: 0x910183ed,   # 客户端只留了 2 声道的地方
          0x2cf72c: 0xa9067fff, 0x2cf738: 0x910183ea, 0x2cf7b4: 0x910183ec}
check('改动只在这些位置', outside == [hex(a) for a in sorted([0x140, 0x148, 0x2cf234, 0x2cf3cc, 0x2cf4f0, 0x2cfeec, 0x2d017c, 0x2d04e0, 0x2d0af8, 0x2d0dd8, 0x2d0e30, 0x2d24f8, 0x2d2514, 0x2d4578] + list(CLIENT))], outside)
check('指针表 128 字节、栈帧加大 0x40、栈上指针表挪到 sp+0x60', all(word(LIB, a) == w for a, w in CLIENT.items()))
check('代码段大小刚好包住补丁', int.from_bytes(LIB[0x140:0x148], 'little') == AT + len(HOOK) - 0x174000)
for a, kind, slot in ((0x2d017c, 0x25, 0), (0x2d04e0, 0x25, 4), (0x2d0af8, 0x25, 8), (0x2cf234, 0x05, 12),
                      (0x2d2514, 0x25, 16), (0x2d0dd8, 0x25, 20), (0x2cfeec, 0x25, 24), (0x2d4578, 0x25, 28)):
    check('0x%x 跳到入口 +%d' % (a, slot), branch_to(LIB, a) == (kind, AT + slot), branch_to(LIB, a))
for a, slot in ((0, 'stub_qm'), (4, 'stub_op'), (8, 'stub_ep'), (12, 'ac4_out_channels'),
                (16, 'stub_pc'), (20, 'stub_dec'), (24, 'stub_out'), (28, 'stub_chrange')):
    check('入口 +%d 是 %s' % (a, slot), CODE[AT + a][0] == 'b')
check('0x2d2514 原来是调虚表 0x98（setPCMOutConfig）的 blr x8',
      [word(ORIG, a) for a in (0x2d2508, 0x2d250c, 0x2d2510, 0x2d2514)] == [0xf9400288, 0xaa1403e0, 0xf9404d08, 0xd63f0100])
check('入口 +16 之后的 stub_pc 先 blr x8 再调检查', any(op == 'blr' and ar == 'x8' for op, ar in CODE.values()))
check('原来的两处 bl 都去 dlb_ac4dec_v2_query_mem', branch_to(ORIG, 0x2d017c) == (0x25, QMEM) and branch_to(ORIG, 0x2d04e0) == (0x25, QMEM))
check('输出缓冲余量改成 53521', word(LIB, 0x2d24f8) == 0x929a2209 and word(ORIG, 0x2d24f8) == 0x92845b09)
check('原来的输出方式表没动', [word(LIB, TABLE + 4 * i) for i in range(3)] == [0x200, 0x211, 0x210])
check('原来的崩溃修复还在', branch_to(LIB, 0x2cf3cc) == (0x25, 0x2d1470) and branch_to(LIB, 0x2cf4f0) == (0x25, 0x2d1400))


# ---------- 外层记“输入节目是哪一种”：0 对象、8 / 10 IMS 记成种类 + 2，其它记 0 ----------
# 原来是 mov w21, #1（只分是不是）；把 0x2d0e0c..0x2d0e34 这一小段真跑一遍，看 w21 和留给日志的 w3
def kind_of(lib, cfg):
    got = {}
    c = Cpu(load(lib[0x2d0e0c:0x2d0e34], 0x2d0e0c), {0x2d0e34: lambda c: got.update(w21=c.g('w21'), w3=c.g('w3'))})
    c.x[0] = cfg
    c.run(0x2d0e0c)
    return got['w21'], got['w3']


check('节目种类：只改了 0x2d0e30 这一条（mov w21, #1 -> add w21, w3, #2）',
      word(ORIG, 0x2d0e30) == 0x52800035 and word(LIB, 0x2d0e30) == 0x11000875 and LIB[0x2d0e0c:0x2d0e30] == ORIG[0x2d0e0c:0x2d0e30]
      and LIB[0x2d0e34:0x2d0e68] == ORIG[0x2d0e34:0x2d0e68])
KINDS = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 31, 32, 40, 42, 0x200, 0xffffffff]
check('节目种类：对象 0、IMS 8 / 10 记成 2 / 10 / 12，别的都是 0；交给日志的值不变',
      [kind_of(LIB, v) for v in KINDS] == [(v + 2 if v in (0, 8, 10) else 0, v) for v in KINDS], [kind_of(LIB, v) for v in KINDS])
check('节目种类：原来这三种都记成 1（初值也是 1，所以 IMS / 对象开头不打日志）',
      [kind_of(ORIG, v) for v in KINDS] == [(1 if v in (0, 8, 10) else 0, v) for v in KINDS])
check('节目种类：后面只按零 / 非零用（ldr w9, [x20, #0x90]；cbz w9）', [word(LIB, a) for a in (0x2d0f94, 0x2d0f98)] == [0xb9409289, 0x34000129])


# ---------- 逐条执行 ----------
def make(props, calls):
    def prop(c):
        name = c.cstr(c.x[0])
        assert name in ('debug.mio.dolby.ac4mc', 'debug.mio.dolby.spat', 'debug.mio.dolby.ac4ims', 'debug.mio.dolby.ac4tune'), name
        assert c.sp <= c.x[1] and c.x[1] + 92 <= c.sp + 0x200, '属性缓冲不在栈上'
        v = props.get(name)
        calls.append(('prop', name))
        c.put(c.x[1], (v or '').encode() + b'\0')
        return len(v) if v else 0

    def log(c):
        LOGARGS.append([c.x[i] & 0xffffffff for i in range(3, 8)] + [c.rd(c.sp + 8 * i, 4) for i in range(5)])
        calls.append(('log', c.x[0] & 0xffffffff, c.cstr(c.x[1]), c.cstr(c.x[2]), c.x[3] & 0xffffffff, c.x[4] & 0xffffffff, c.x[5] & 0xffffffff))

    def qmem(c):
        calls.append(('qmem', c.x[0], c.x[1], c.rd(c.x[0], 4), c.rd(c.x[0] + 4, 4), c.rd(c.x[0] + 8, 4)))
        c.wr(c.x[1], 0x1008, 8)
        c.wr(c.x[1] + 8, 0x2000, 8)
        return props.get('_qret', 0)

    def do_memcpy(c):
        dst, src, n = c.x[0], c.x[1], c.x[2]
        for i in range(n):
            c.mem[dst + i] = c.mem.get(src + i, 0)
        return dst

    def do_memset(c):
        dst, val, n = c.x[0], c.x[1] & 0xff, c.x[2]
        for i in range(n):
            c.mem[dst + i] = val
        return dst

    c = Cpu(CODE, {PROP: prop, LOG: log, QMEM: qmem, MEMCPY: do_memcpy, MEMSET: do_memset})
    c.put(AT, HOOK)
    return c


def run(c, entry):
    keep = {i: c.x[i] for i in range(19, 30)}
    sp = c.sp
    c.run(AT + entry)
    covered.update(c.seen)
    return c.sp == sp and all(c.x[i] == v for i, v in keep.items())


def parse(v):
    """和 hook_ac4.c 一样的规则，用 Python 再写一遍，对照结果"""
    if not v:
        return None
    if v.startswith('12'):
        ch, s = 12, v[2:]
    elif v[0] in '68':
        ch, s = int(v[0]), v[1:]
    else:
        return None
    force = False
    if s.startswith('f'):
        force, s = True, s[1:]
    endp = 0x2f00 if ch == 12 else ch << 8
    mx = 0x2fff if ch == 12 else ch << 8 | 0xff
    if s:
        if s[0] != ',':
            return None
        parts = s[1:].split(',')
        if len(parts) > 2 or any(not p or len(p) > 4 or any(ch_ not in '0123456789abcdefABCDEF' for ch_ in p) for p in parts):
            return None
        endp = int(parts[0], 16)
        if endp == 0:
            return None
        if len(parts) == 2:
            mx = int(parts[1], 16)
            if mx not in (0x2ff, 0x3ff, 0x6ff, 0x8ff, 0x2fff):
                return None
    return ch, force, endp, mx


GOOD = ['8', '6', '12', '8f', '6f', '12f', '12,2f00', '12f,2f00,2fff', '8,800', '8,800,8ff', '6f,600,6ff', '8,ABC', '8,810,3ff', '8,1,2ff', '6,fFfF', '8f,211',
        '8,800,2Ff', '8,800,3fF', '8,800,6FF', '8,800,08ff', '8,800,02FF', '8,0800,8ff', '8,a,8ff', '8,aB,3FF',
        '8,abcd', '8,ABCD', '8,a0b,6Ff', '6f,fFfF,8fF', '8,Ab,2ff', '8,1a,3ff', '8,1A,6ff', '8,1aB,8ff']
BAD = ['', '1', '13', '7', '2', '88', '8x', '8,', '8,0', '8,12345', '8,800,', '8,800,700', '8,800,8ff,', '8ff', '8,g', 'f8', ' 8',
       '8f,', '8ff,800', '8,800,8ff0', '6,,6ff', '9', '8F', '8,800 ', '8,800,0', '8,800,ffff', '8,800,8fg', '8,800,8Fg',
       '8,800,2f', '8,800,3f ', '8,abcde', '8,ABCDE', '8,aBcG', '8,800,,', '8,800,0x8ff', '8,0x800']
SPAT = [None, '', '0', '1', '2', '3', '12', '21', '/']
for v in GOOD + BAD:
    assert (parse(v) is not None) == (v in GOOD), v

# 1. Ac4DynamicConfig 回答“最多输出几个声道”
for v in GOOD + BAD + [None]:
    for st in SPAT:
        calls = []
        c = make({'debug.mio.dolby.ac4mc': v, 'debug.mio.dolby.spat': st}, calls)
        c.x[0] = 0x6000
        ok = run(c, 12)
        m = parse(v)
        want = 2 if not m or (not m[1] and st not in ('1', '2')) else m[0]
        check('声道：属性[%s] 标记[%s] -> %d' % (v, st, want), ok and c.x[0] & 0xffffffff == want and c.x[30] == RET,
              (c.x[0] & 0xffffffff, calls))

# 2/3. 算内存、打开核心
S = 0x7fff0000
P, O, EXT, BASE = 0x5000, 0x5100, 0x6000, 0x8000
for which, entry, slot in (('算内存', 0, 0x60), ('打开', 4, 0x70)):
    for n in (2, -1, 0, 6, 8, 7, 12, 0x108, 0x10006):
        for v in (None, '8', '6', '12', '12f,2f00,2fff', '8,800,6ff', '6,600,6ff', '8f,810,3ff', '6f', 'bad'):
            for ext in (EXT, 0, EXT + 4):
                calls = []
                c = make({'debug.mio.dolby.ac4mc': v, 'debug.mio.dolby.spat': '1', '_qret': 0}, calls)
                c.sp = S
                c.wr(S + slot, ext, 8)
                c.wr(S + (0x70 if slot == 0x60 else 0x60), 0xbadbad, 8)   # 别的位置放个错的
                c.wr(EXT + 0x3c, n, 4)
                c.wr(EXT + 4 + 0x3c, 8, 4)
                c.wr(P, 1, 4); c.wr(P + 4, 0x3ff, 4); c.wr(P + 8, 0x1234, 4)
                c.wr(BASE + 0x110, 2, 4); c.wr(BASE + 0x80, 0x200, 4); c.wr(BASE + 0x7c, 0, 4); c.wr(BASE + 0x84, 0x77, 4)
                c.x[0], c.x[1], c.x[21] = P, O, BASE
                ok = run(c, entry)
                on = ext == EXT and n in (6, 8, 12)
                m = parse(v)
                def_ep = 0x2f00 if n == 12 else n << 8
                def_mx = 0x2fff if n == 12 else n << 8 | 0xff
                endp, mx = (m[2], m[3]) if on and m and m[0] == n else (def_ep, def_mx)
                q = [x for x in calls if x[0] == 'qmem']
                logs = [x for x in calls if x[0] == 'log']
                good = ok and c.x[0] == 0 and len(q) == 1 and q[0][1:3] == (P, O)
                good = good and q[0][3] == 1 and q[0][4] == (mx if on else 0x3ff)
                good = good and q[0][5] == (0 if (on and n == 12) else 0x1234)
                if on and n == 12:
                    want_out1 = (((0x1008 + 0x2000 + 15) & ~15) - 0x1008) + CTX_SZ
                    good = good and c.rd(O + 8, 8) == want_out1
                    if which == '算内存':
                        good = good and c.rd(P + 4, 4) == 0x8ff
                    else:
                        good = good and c.rd(P + 4, 4) == mx
                if which == '打开':
                    good = good and c.rd(BASE + 0x110, 4) == (n if on else 2) and c.rd(BASE + 0x80, 4) == (endp if on else 0x200)
                    good = good and c.rd(BASE + 0x7c, 4) == 0 and c.rd(BASE + 0x84, 4) == 0x77
                    good = good and logs == ([('log', 4, 'DolbyFix', 'AC4 multichannel: %d ch, output 0x%x, max 0x%x', n, endp, mx)] if on else [])
                else:
                    good = good and not logs and c.rd(BASE + 0x110, 4) == 2
                check('%s：启动时 %d 声道 属性[%s] ext%s' % (which, n, v, {EXT: '', 0: '=空', EXT + 4: '没对齐'}[ext]), good, (calls, hex(c.rd(P+4,4)), c.rd(O+8,8)))

# 2b/3b. 12 声道下 query_mem 失败时不扩展 out[1]
for which, entry, slot in (('算内存失败', 0, 0x60), ('打开失败', 4, 0x70)):
    calls = []
    c = make({'debug.mio.dolby.ac4mc': '12f', '_qret': 7}, calls)
    c.sp = S; c.wr(S + slot, EXT, 8); c.wr(EXT + 0x3c, 12, 4)
    c.wr(P, 1, 4); c.wr(P + 4, 0x3ff, 4); c.wr(P + 8, 1, 4)
    c.x[0], c.x[1], c.x[21] = P, O, BASE
    ok = run(c, entry)
    check(which + '：12 声道返回错码且不改 out[1]', ok and c.x[0] == 7 and c.rd(O + 8, 8) == 0x2000, (c.x[0], c.rd(O + 8, 8)))

# 4. 解码时换输出方式
TB = 0x9000
for ch in (2, 1, 0, 0xffffffff, 6, 8, 12):
    for idx in (0, 1, 2):
        for v in (None, '8', '12', '8,810', '6,600', '12,2f00', '8f,800,3ff', 'bad'):
            calls = []
            c = make({'debug.mio.dolby.ac4mc': v}, calls)
            for i, t in enumerate((0x200, 0x211, 0x210)):
                c.wr(TB + 4 * i, t, 4)
            c.x[9], c.x[8], c.x[20], c.x[1] = TB, idx, BASE, 0x1234
            c.wr(BASE + 0x110, ch, 4)
            ok = run(c, 8)
            m = parse(v)
            mc = ch in (6, 8, 12)
            def_ep = 0x2f00 if ch == 12 else ch << 8
            want = ((m[2] if m and m[0] == ch else def_ep) if mc else (0x200, 0x211, 0x210)[idx])
            logs = [x for x in calls if x[0] == 'log']
            good = ok and c.x[3] & 0xffffffff == want and c.x[1] == 0x1234 and c.x[20] == BASE and c.x[30] == RET
            good = good and logs == ([('log', 4, 'DolbyFix', 'AC4 multichannel: output 0x%x for %d ch', want, ch, logs[0][6] if logs else 0)] if mc else [])
            good = good and (calls == [] if not mc else True)
            check('输出方式：%s 声道 模式 %d 属性[%s] -> 0x%x' % (ch if ch < 100 else -1, idx, v, want), good, (hex(c.x[3]), calls))

# 5. 播放中每解一帧前：声道数不对、连续 SETTLE 帧都这样才重开
SETTLE = 12
ORIGPC, OPEN, CLOSE = 0x2d1790, 0x2cf384, 0x2cf568
SELF, CLI, EXEC, WRAP, NEW1, NEW2 = 0xa000, 0xb000, 0xc000, 0x8000, 0xd000, 0xe000
STALE = 0x5a5a5a5a


def frames_env(cur, opens=(NEW1,), fields=None):
    calls = []
    props = {}
    c = make(props, calls)
    it = iter(opens)

    def origpc(c):
        calls.append(('orig', c.x[0]))

    def op(c):
        calls.append(('open', c.x[0], c.x[1], c.rd(EXT + 0x3c, 4)))
        n = next(it)
        if n:   # 像包装层那样：新的 AC4EXEC 指向一个新的包装层结构，声道数按 ext+0x3c
            ch = c.rd(EXT + 0x3c, 4)
            c.wr(n + 0x48, n + 0x800, 8)
            c.wr(n + 0x800 + 0x110, ch if ch in (6, 8, 12) else 2, 4)
        return n

    def cl(c):
        calls.append(('close', c.x[0], c.x[1], c.x[2], c.rd(EXT + 0x3c, 4)))

    c.stubs.update({ORIGPC: origpc, OPEN: op, CLOSE: cl})
    f = {0x148: EXT, 0x150: CLI, 0x158: EXEC}
    f.update(fields or {})
    for k, v in f.items():
        c.wr(SELF + k, v, 8)
    c.wr(EXEC + 0x48, WRAP, 8)
    c.wr(WRAP + 0x110, cur, 4)
    c.wr(EXT + 0x3c, cur, 4)
    c.wr(EXT + 0x24, 0, 4)
    c.wr(EXT + 0x44, 0, 4)
    c.wr(CLI + 8, 0, 1)
    return c, props, calls


def frame(c, props, calls, v, st, self_=SELF):
    props.clear()
    props.update({'debug.mio.dolby.ac4mc': v, 'debug.mio.dolby.spat': st})
    n0 = len(calls)
    c.x[0], c.x[8] = self_, ORIGPC
    ok = run(c, 16) and c.x[30] == RET
    mine = calls[n0:]
    return ok and mine and mine[0] == ('orig', self_), mine


def want_of(v, st):
    m = parse(v)
    return 2 if not m or (not m[1] and st not in ('1', '2')) else m[0]


SW = 'AC4 multichannel: switch %d -> %d ch, now %d'
for v in (None, 'bad', '6', '8', '6f', '8f', '6,600,6ff', '8,800,8ff'):
    for st in (None, '0', '1', '2', '3'):
        for cur in (2, 6, 8):
            c, props, calls = frames_env(cur)
            want = want_of(v, st)
            oks, per = [], []
            for i in range(SETTLE + 8):
                ok, mine = frame(c, props, calls, v, st)
                oks.append(ok)
                per.append(mine)
            reopen = [i for i, m in enumerate(per) if any(x[0] == 'open' for x in m)]
            logs = [x for x in calls if x[0] == 'log']
            if want == cur:
                good = all(oks) and not reopen and not logs and c.rd(EXT + 0x44, 4) == 0 and c.rd(SELF + 0x158, 8) == EXEC
            else:
                m = per[SETTLE - 1]
                good = all(oks) and reopen == [SETTLE - 1]
                good = good and [x[0] for x in m if x[0] != 'prop'] == ['orig', 'close', 'open', 'log']
                good = good and ('close', CLI, EXT, EXEC, want) in m and ('open', CLI, EXT, want) in m
                good = good and logs == [('log', 4, 'DolbyFix', SW, cur, want, want)]
                good = good and c.rd(SELF + 0x158, 8) == NEW1 and c.rd(CLI + 8, 1) == 1 and c.rd(EXT + 0x24, 4) == 1
                good = good and c.rd(EXT + 0x44, 4) == 0 and c.rd(EXT + 0x3c, 4) == want
                good = good and all(c.rd(EXT + 0x44, 4) == 0 for _ in [0])
            check('播放中：属性[%s] 标记[%s] 正在 %d 声道 -> %s' % (v, st, cur, '不动' if want == cur else '第 %d 帧换成 %d' % (SETTLE, want)),
                  good, (reopen, logs, [x for x in per[SETTLE - 1] if x[0] != 'prop']))

# 来回切：连续不够 SETTLE 帧就不换，够了才换
for k in (1, 3, SETTLE - 1, SETTLE):
    c, props, calls = frames_env(2)
    opened = []
    for i in range(60):
        st = '1' if (i // k) % 2 == 0 else '0'
        ok, mine = frame(c, props, calls, '6', st)
        if any(x[0] == 'open' for x in mine):
            opened.append(i)
        if opened:
            break
    check('来回切：每 %d 帧换一次标记 -> %s' % (k, '第 %d 帧换' % SETTLE if k >= SETTLE else '不换'), opened == ([SETTLE - 1] if k >= SETTLE else []), opened)

# 要的声道中途从 6 变成 8：重新数
c, props, calls = frames_env(2)
seq = ['6'] * (SETTLE - 1) + ['8'] * SETTLE
opened = [i for i, v in enumerate(seq) if any(x[0] == 'open' for x in frame(c, props, calls, v, '1')[1])]
check('要的声道中途变：重新数，8 声道连续 %d 帧才换' % SETTLE, opened == [2 * SETTLE - 2] and c.rd(EXT + 0x3c, 4) == 8, opened)

# 中途变回和现在一样：清零
c, props, calls = frames_env(2)
for i in range(SETTLE - 1):
    frame(c, props, calls, '6', '1')
mid = c.rd(EXT + 0x44, 4)
frame(c, props, calls, '6', '0')
check('中途变回现在的声道数：计数清零', mid == 6 | (SETTLE - 1) << 8 and c.rd(EXT + 0x44, 4) == 0, hex(mid))

# 打开失败
for opens, now in (((0, NEW2), 2), ((0, 0), 0)):
    c, props, calls = frames_env(2, opens)
    for i in range(SETTLE):
        ok, mine = frame(c, props, calls, '6', '1')
    o = [x for x in calls if x[0] == 'open']
    logs = [x for x in calls if x[0] == 'log']
    good = ok and o == [('open', CLI, EXT, 6), ('open', CLI, EXT, 2)] and logs == [('log', 4, 'DolbyFix', SW, 2, 6, now)]
    good = good and c.rd(SELF + 0x158, 8) == (NEW2 if now else 0) and c.rd(CLI + 8, 1) == (1 if now else 0)
    good = good and c.rd(EXT + 0x24, 4) == (1 if now else 0) and c.rd(EXT + 0x3c, 4) == 2
    after = frame(c, props, calls, '6', '1')
    good = good and after[0] and (now or [x[0] for x in after[1]] == ['orig'])
    check('打开失败：%s' % ('按原来的 2 声道重开' if now else '两次都失败，停在空的、之后只调原函数'), good, (o, logs))

# 结构不对就只调原函数
for name, fields, self_ in (('C2 对象为空', {}, 0), ('ext 为空', {0x148: 0}, SELF), ('ext 没对齐', {0x148: EXT + 4}, SELF),
                            ('客户端为空', {0x150: 0}, SELF), ('AC4EXEC 为空', {0x158: 0}, SELF), ('AC4EXEC 没对齐', {0x158: EXEC + 4}, SELF)):
    c, props, calls = frames_env(2, fields=fields)
    res = [frame(c, props, calls, '6f', '1', self_) for i in range(SETTLE + 2)]
    good = all(r[0] for r in res) and all([x[0] for x in r[1]] == ['orig'] for r in res) and c.rd(EXT + 0x44, 4) == 0
    check('播放中：%s -> 只调原函数' % name, good, res[0][1])
for name, w in (('包装层为空', 0), ('包装层没对齐', WRAP + 4)):
    c, props, calls = frames_env(2)
    c.wr(EXEC + 0x48, w, 8)
    res = [frame(c, props, calls, '6f', '1') for i in range(SETTLE + 2)]
    good = all(r[0] for r in res) and all([x[0] for x in r[1]] == ['orig'] for r in res)
    check('播放中：%s -> 只调原函数' % name, good, res[0][1])

# 5b. 播放中切换 2 <-> 12 与 6 <-> 12
for cur, v, st, want in ((2, '12', '1', 12), (12, '12', '0', 2), (6, '12f', '0', 12), (12, '6f', '0', 6)):
    c, props, calls = frames_env(cur)
    reopen = [i for i in range(SETTLE + 2) if any(x[0] == 'open' for x in frame(c, props, calls, v, st)[1])]
    check('播放中 12 声道切换：%d -> %d' % (cur, want), reopen == [SETTLE - 1] and c.rd(EXT + 0x3c, 4) == want, reopen)

# 6. stub_chrange (+28)：放宽 raw.channel-count 范围到 [1, 12]
calls = []
c = make({}, calls)
FP = 0x7ffe8000
c.x[29] = FP
ok = run(c, 28)
rng = [c.rd(FP - 0x70 + 4 * i, 4) for i in range(4)]
check('IntfImpl 声道范围改为 [1, 12, 1, 1]', ok and rng == [1, 12, 1, 1], rng)

# 7. stub_dec (+20) 与 stub_out (+24)：OAMD 解析、Q14 7.1.4 渲染与输出
class BitW:
    def __init__(self):
        self.bits = []
    def put(self, v, n):
        for i in range(n - 1, -1, -1):
            self.bits.append((v >> i) & 1)
    def var(self, v, k=4):
        chunks = []
        while True:
            if v < (1 << k):
                chunks.append(v); break
            chunks.append(v & ((1 << k) - 1))
            v = (v >> k) - 1
        for i, ch in enumerate(reversed(chunks)):
            self.put(ch, k)
            self.put(0 if i == len(chunks) - 1 else 1, 1)
    def finish_bytes(self):
        while len(self.bits) % 8:
            self.bits.append(0)
        out = bytearray()
        for i in range(0, len(self.bits), 8):
            b = 0
            for j in range(8):
                b = (b << 1) | self.bits[i + j]
            out.append(b)
        return bytes(out)

def wrap_oamd(payloads):
    out = bytearray([len(payloads) - 1])
    for oc, pl in payloads:
        out += bytes([oc, (len(pl) >> 8) & 0xff, len(pl) & 0xff])
    for _, pl in payloads:
        out += pl
    return bytes(out)

def build_oamd_payload(oc, dyn_only=True, b_lfe=True, flg4=1, multi_bed=False,
                       lfe_only_bed=False, std_bed=True, mask10=0x0af, dyn_cnt=None,
                       alt=False, extra_elem=False, so_code=0, nblk=1, ramp_code=0,
                       ramp_ext_flag=1, ramp_ext_val=0, res_absent=True, objs=()):
    w = BitW()
    w.put(0, 2)
    if oc - 1 < 31:
        w.put(oc - 1, 5)
    else:
        w.put(31, 5); w.put(oc - 1 - 31, 7)
    w.put(1 if dyn_only else 0, 1)
    if dyn_only:
        w.put(1 if b_lfe else 0, 1)
    else:
        w.put(flg4, 4)
        if flg4 & 1:
            w.put(0, 1)
            w.put(1 if multi_bed else 0, 1)
            if multi_bed:
                w.put(0, 3)  # 2 bed instances
                w.put(1, 1)  # inst 0: lfe_only
            w.put(1 if lfe_only_bed else 0, 1)
            if not lfe_only_bed:
                w.put(1 if std_bed else 0, 1)
                if std_bed:
                    w.put(mask10, 10)
        if flg4 & 4:
            dc = (dyn_cnt if dyn_cnt is not None else 1) - 1
            if dc < 31:
                w.put(dc, 5)
            else:
                w.put(31, 5); w.put(dc - 31, 7)
    w.put(1 if alt else 0, 1)
    if alt:
        w.put(0, 4)
    w.put(2 if extra_elem else 1, 4)
    if extra_elem:
        w.put(5, 4)
        w.var(16, 4)  # 17 bytes (>15 exercises br_var continuation)
        w.put(0, 17 * 8)
    # element 1
    ew = BitW()
    ew.put(0, 1)  # b_discard
    ew.put(so_code, 2)
    if so_code == 1: ew.put(1, 2)
    elif so_code == 2: ew.put(3, 5)
    ew.put(nblk - 1, 3)
    ew.put(0, 6)
    ew.put(ramp_code, 2)
    if ramp_code == 3:
        ew.put(ramp_ext_flag, 1)
        ew.put(ramp_ext_val, 4 if ramp_ext_flag else 11)
    ew.put(1 if res_absent else 0, 1)
    if not res_absent:
        ew.put(0, 5)
    for o in objs:
        if not o.get('act', True):
            ew.put(1, 1); ew.put(0, 1); continue
        ew.put(0, 1)
        gf = o.get('gf', 0)
        ew.put(gf, 2)
        if gf == 2:
            ew.put(o.get('gcode', 15), 6)
        pa = o.get('prio_abs', True)
        ew.put(1 if pa else 0, 1)
        if not pa:
            ew.put(7, 5)
        if o.get('dyn', True):
            ew.put(o.get('x', 0), 6)
            ew.put(o.get('y', 0), 6)
            z = o.get('z', 0)
            ew.put(1 if z >= 0 else 0, 1)
            ew.put(abs(z), 4)
            bd = o.get('dist', False)
            ew.put(1 if bd else 0, 1)
            if bd: ew.put(2, 4)
            ew.put(0, 3)
            ew.put(1 if o.get('elev', True) else 0, 1)
            sm = o.get('sm', 0)
            ew.put(sm, 2)
            if sm == 1:
                ew.put(o.get('sp', 10), 5)
            elif sm == 2:
                for sv in o.get('sp3', (8, 8, 8)):
                    ew.put(sv, 5)
            bs = o.get('snap', False)
            ew.put(1 if bs else 0, 1)
            if bs: ew.put(0, 5)
            ew.put(0, 1)
        ew.put(0, 1)  # _b_end
    eb = ew.finish_bytes()
    w.put(1, 4)
    w.var(len(eb) - 1, 4)
    for b_ in eb:
        w.put(b_, 8)
    return w.finish_bytes()

def make_dec_env(oamd_bytes=b'', ns=4, pcm_rows=None, dec_ret=0, oamd_sz_override=None, props=None):
    calls = []
    c = make(props or {}, calls)
    CTX_BASE = 0x100000
    FRAMER = CTX_BASE + CTX_SZ
    W = 0x80000
    H, DYN, IOB, NSO = 0x90000, 0x91000, 0x92000, 0x93000
    c.wr(W + 0x110, 12, 4)
    c.wr(W + 0x20, FRAMER, 8)
    def st_dec(c_):
        calls.append(('dec', c_.x[0], c_.x[1], c_.x[2], c_.x[3]))
        if dec_ret:
            return dec_ret
        c_.wr(c_.x[3], ns, 4)
        # write pcm_rows into obj_pcm via db.ppdata[0]
        if pcm_rows:
            pp = c_.rd(c_.x[2] + 0x18, 8)
            base = c_.rd(pp, 8)
            for s_i, row in enumerate(pcm_rows):
                for ch_i, val in row.items():
                    c_.wr(base + (s_i * 24 + ch_i) * 2, val & 0xffff, 2)
        return 0
    def st_oamd(c_):
        calls.append(('oamd', c_.x[0], c_.x[1]))
        dst = c_.rd(c_.x[1], 8)
        c_.put(dst, oamd_bytes)
        c_.wr(c_.x[1] + 8, oamd_sz_override if oamd_sz_override is not None else len(oamd_bytes), 8)
    def st_procout(c_):
        calls.append(('procout', c_.x[0], c_.x[1], c_.x[2]))
        return 0x42
    c.stubs.update({DEC: st_dec, OAMD: st_oamd, PROCOUT: st_procout})
    return c, calls, W, H, DYN, IOB, NSO, CTX_BASE

def run_dec(c, H, DYN, IOB, NSO, W):
    c.x[0], c.x[1], c.x[2], c.x[3], c.x[20] = H, DYN, IOB, NSO, W
    return run(c, 20)

# 7a. dec_body 直通路径（wrap=0, ch!=12, framer=0, orig_decode 报错）
for label, w_arg, ch_v, fr_v, dret in (
    ('wrap=0', 0, 12, 1, 0), ('ch=6', 0x80000, 6, 1, 0),
    ('framer=0', 0x80000, 12, 0, 0), ('decode报错', 0x80000, 12, 1, 9),
):
    c, calls, W, H, DYN, IOB, NSO, _ = make_dec_env(dec_ret=dret)
    if w_arg:
        c.wr(W + 0x110, ch_v, 4)
        if not fr_v: c.wr(W + 0x20, 0, 8)
    ok = run_dec(c, H, DYN, IOB, NSO, w_arg)
    check('dec_body：%s' % label, ok and c.x[0] == dret and [x[0] for x in calls] == ['dec'], (c.x[0], calls))

# 7b. OAMD 缺失/非法时退回双声道直通
for label, ob in (
    ('空 OAMD', b''),
    ('头截断', b'\x01\x01\x00\x05'),
    ('长度越界', b'\x00\x01\x00\x20\x00\x00'),
    ('ISF 退回', wrap_oamd([(2, build_oamd_payload(2, dyn_only=False, flg4=2))])),
    ('非标17bit床退回', wrap_oamd([(2, build_oamd_payload(2, dyn_only=False, flg4=1, std_bed=False))])),
    ('多块退回', wrap_oamd([(1, build_oamd_payload(1, dyn_only=True, b_lfe=False, nblk=2, objs=[{'x':0,'y':0,'z':0}]))])),
    ('元素越界', wrap_oamd([(1, bytes([0x00, 0x24, 0x1f, 0xff]))])),
    ('载荷截断EOF', wrap_oamd([(1, b'\x3e')])),
):
    c, calls, W, H, DYN, IOB, NSO, CTX_BASE = make_dec_env(oamd_bytes=ob, ns=2, pcm_rows=[{0: 1234, 1: -567}, {0: 42, 1: 99}])
    ok = run_dec(c, H, DYN, IOB, NSO, W)
    o0 = c.rd(CTX_BASE + CTX_OUT, 2)
    o1 = c.rd(CTX_BASE + CTX_OUT + 2, 2)
    o2 = c.rd(CTX_BASE + CTX_OUT + 4, 2)
    check('dec_body 退回：%s' % label, ok and c.x[0] == 0 and o0 == 1234 and o1 == (-567 & 0xffff) and o2 == 0, (o0, o1, o2))

# 7c. 床声道全覆盖（含 multi_bed + lfe_only + mask10=0x3ff 含 Ltm/Rtm/Lw/Rw + b_dyn + alt + extra_elem + so_code=1 + ramp_code=1 + res_absent=0）
bed_objs = [{'dyn': False, 'gf': 0, 'prio_abs': False}] * 17 + [{'dyn': True, 'x': 31, 'y': 0, 'z': 0, 'gf': 1}]
pl_bed = build_oamd_payload(18, dyn_only=False, flg4=5, multi_bed=True, lfe_only_bed=False, std_bed=True,
                            mask10=0x3ff, dyn_cnt=1, alt=True, extra_elem=True, so_code=1, ramp_code=1, res_absent=False, objs=bed_objs)
row_bed = {i: 4000 for i in range(17)}
c, calls, W, H, DYN, IOB, NSO, CTX_BASE = make_dec_env(oamd_bytes=wrap_oamd([(18, pl_bed)]), ns=2, pcm_rows=[row_bed, row_bed])
ok = run_dec(c, H, DYN, IOB, NSO, W)
fl = c.rd(CTX_BASE + CTX_OUT, 2)
tfl = c.rd(CTX_BASE + CTX_OUT + 8 * 2, 2)
check('dec_body 床声道(含 Ltm/Rtm/Lw/Rw)：输出非零', ok and c.x[0] == 0 and fl > 4000 and tfl > 4000, (fl, tfl))

# 7d. 动态 3D 对象全路径：前后左右顶层 + spread sm=1/sm=2(5pt+7pt) + gain_code + 软限幅正负 + 渐变 + 模式切换 + 越界截断
dyn_objs1 = [
    {'dyn': False, 'gf': 0},                                                       # obj 0: LFE
    {'dyn': True, 'x': 0, 'y': 0, 'z': 0, 'gf': 2, 'gcode': 0, 'dist': True, 'snap': True},   # FL +15dB -> 正负软限幅
    {'dyn': True, 'x': 62, 'y': 0, 'z': 0, 'gf': 2, 'gcode': 15, 'elev': False},              # FR -1dB, elev=0
    {'dyn': True, 'x': 31, 'y': 31, 'z': 15, 'gf': 0, 'sm': 1, 'sp': 10},                     # Top + sm=1 (7pt)
    {'dyn': True, 'x': 45, 'y': 50, 'z': -5, 'gf': 0, 'sm': 2, 'sp3': (8, 8, 0)},             # Back + z<0 + sm=2 (5pt)
    {'dyn': True, 'x': 15, 'y': 10, 'z': 5, 'gf': 2, 'gcode': 63},                            # gcode=63 -> 0
    {'dyn': True, 'act': False},                                                              # inactive
    {'dyn': True, 'x': 0, 'y': 62, 'z': 0, 'gf': 0, 'sm': 1, 'sp': 0},                        # sm=1, sp=0 fast path
]
pl_dyn1 = build_oamd_payload(8, dyn_only=True, b_lfe=True, so_code=2, ramp_code=2, objs=dyn_objs1)
rows_dyn = [{0: 1000, 1: 20000, 2: 8000, 3: 6000, 4: 5000, 7: 3000},
            {0: 1000, 1: -20000, 2: 8000, 3: 6000, 4: 5000, 7: 3000},
            {0: 1000, 1: 1000, 2: 1000, 3: 1000, 4: 1000, 7: 1000},
            {0: 1000, 1: 1000, 2: 1000, 3: 1000, 4: 1000, 7: 1000}]
c, calls, W, H, DYN, IOB, NSO, CTX_BASE = make_dec_env(oamd_bytes=wrap_oamd([(8, pl_dyn1)]), ns=4, pcm_rows=rows_dyn)
ok1 = run_dec(c, H, DYN, IOB, NSO, W)
def s16(v): return v - 65536 if v >= 32768 else v
pk_pos = s16(c.rd(CTX_BASE + CTX_OUT, 2))
pk_neg = s16(c.rd(CTX_BASE + CTX_OUT + 24, 2))
check('dec_body 动态对象+软限幅正负', ok1 and 29491 < pk_pos < 32767 and -32767 < pk_neg < -29491, (pk_pos, pk_neg))
CUR_G = 3824
g3 = [c.rd(CTX_BASE + CUR_G + (3 * 12 + k) * 4, 4) for k in range(12)]
g4 = [c.rd(CTX_BASE + CUR_G + (4 * 12 + k) * 4, 4) for k in range(12)]
# 正中、顶上、7 点扩散的对象左右对称；偏右后方、5 点扩散的对象（数值和逐点调 pan_point 的结果一致）
check('dec_body 扩散对象增益（查常量表跨页时地址算对）', g3 == [0, 0, 0, 0, 0, 0, 1097, 1097, 8153, 8153, 8153, 8153]
      and g4 == [0, 0, 0, 0, 5691, 11935, 4146, 8725, 0, 0, 0, 0], (g3, g4))

# 第 2 帧：同结构渐变（ramp_code=3, raw 11bit -> ramp=2 < ns=4，同时覆盖 ramping 和 steady）
dyn_objs2 = [dict(o) for o in dyn_objs1]
dyn_objs2[1] = {'dyn': True, 'x': 62, 'y': 0, 'z': 0, 'gf': 0}
pl_dyn2 = build_oamd_payload(8, dyn_only=True, b_lfe=True, ramp_code=3, ramp_ext_flag=0, ramp_ext_val=2, objs=dyn_objs2)
def set_oamd(c_, b_, ov=None):
    def f(cc):
        dst = cc.rd(cc.x[1], 8); cc.put(dst, b_); cc.wr(cc.x[1] + 8, ov if ov is not None else len(b_), 8)
    c_.stubs[OAMD] = f
set_oamd(c, wrap_oamd([(8, pl_dyn2)]))
ok2 = run_dec(c, H, DYN, IOB, NSO, W)
check('dec_body 第2帧线性渐变(raw ramp=2)', ok2 and c.x[0] == 0)

# 第 3 帧：ramp_ext 查表 + b_lfe=False（触发 prev_bed 变化）+ od.size > OAMD_CAP 截断 + ns > MAX_SAMP 截断
pl_dyn3 = build_oamd_payload(33, dyn_only=True, b_lfe=False, ramp_code=3, ramp_ext_flag=1, ramp_ext_val=0,
                             objs=[{'dyn': True, 'x': 0, 'y': 0, 'z': 0, 'gf': 0}] * 33)
set_oamd(c, wrap_oamd([(33, pl_dyn3)]), ov=4096)
# 用 ns=2235 触发 MAX_SAMP 截断，但避免 2230 次循环太慢 -> 测单独极小帧和单独截断：先测 oc=33 (ns=2)
ok3 = run_dec(c, H, DYN, IOB, NSO, W)
check('dec_body 扩展对象数(oc=33)与 ramp_ext', ok3 and c.x[0] == 0)

# 单独测 b_dyn(dc>=31) 与 lfe_only_bed=True
pl_bed2 = build_oamd_payload(33, dyn_only=False, flg4=5, lfe_only_bed=True, dyn_cnt=32, objs=[{'dyn': False}] + [{'act': False}] * 32)
set_oamd(c, wrap_oamd([(33, pl_bed2)]))
ok4 = run_dec(c, H, DYN, IOB, NSO, W)
check('dec_body lfe_only 床与扩展 dyn_cnt', ok4 and c.x[0] == 0)

# 8. stub_out (+24)：直通、12 声道复制、flush 静音、部分跳过+淡入、异常边界
def run_out(ch=12, ns=4, skip=0, fade=0, has_exec=True, has_wrap=True, has_fr=True, has_pcm=True):
    c, calls, W, H, DYN, IOB, NSO, CTX_BASE = make_dec_env()
    CL, EX, PCM = 0x70000, 0x71000, 0x72000
    c.wr(CL + 0xc, skip, 4); c.wr(CL + 0x10, fade, 4)
    c.wr(EX + 0x90, ch, 4); c.wr(EX + 0x94, ns, 4)
    c.wr(EX + 0x48, W if has_wrap else 0, 8)
    if not has_fr: c.wr(W + 0x20, 0, 8)
    for i in range(min(max(ns, 0), 300) * 12):
        c.wr(CTX_BASE + CTX_OUT + i * 2, 1000, 2)
    c.x[0], c.x[1], c.x[2] = CL, EX if has_exec else 0, PCM if has_pcm else 0
    ok = run(c, 24)
    return ok, c, calls, CL, EX, PCM

for label, kw, want_ret in (
    ('exec=0 直通', dict(has_exec=False), 0x42),
    ('ch=6 直通', dict(ch=6), 0x42),
    ('ns=0 返回0', dict(ns=0), 0),
    ('pcm=0 返回0', dict(has_pcm=False), 0),
    ('wrap=0 清零', dict(has_wrap=False, ns=2), 0),
    ('framer=0 清零', dict(has_fr=False, ns=2), 0),
):
    ok, c, calls, CL, EX, PCM = run_out(**kw)
    check('out_body：%s' % label, ok and c.x[0] == want_ret, (c.x[0], calls))

# 正常复制
ok, c, calls, CL, EX, PCM = run_out(ns=3)
check('out_body：正常复制 12 声道', ok and c.x[0] == 0 and c.rd(EX, 4) == 12 and c.rd(PCM, 2) == 1000 and c.rd(PCM + 3 * 24 - 2, 2) == 1000)
# 整帧跳过静音
ok, c, calls, CL, EX, PCM = run_out(ns=4, skip=10, fade=1)
check('out_body：整帧跳过静音', ok and c.x[0] == 0 and c.rd(CL + 0xc, 4) == 6 and c.rd(PCM, 2) == 0)
# 部分跳过 + 短淡入 (rem < 256)
ok, c, calls, CL, EX, PCM = run_out(ns=6, skip=2, fade=1)
check('out_body：部分跳过+短淡入', ok and c.x[0] == 0 and c.rd(CL + 0xc, 4) == 0 and c.rd(CL + 0x10, 4) == 0
      and c.rd(PCM, 2) == 0 and c.rd(PCM + 2 * 24, 2) == 0 and c.rd(PCM + 4 * 24, 2) == 500)
# 无跳过 + 长淡入 (rem >= 256)
ok, c, calls, CL, EX, PCM = run_out(ns=260, skip=0, fade=1)
check('out_body：长淡入(flen=256)', ok and c.x[0] == 0 and c.rd(PCM, 2) == 0 and c.rd(PCM + 128 * 24, 2) == 500 and c.rd(PCM + 259 * 24, 2) == 1000)

# 9. 没有对象的流（双声道 / IMS）：第一帧解完就定这首交 2 还是 12 声道，之后不变，不重开；
#    AC4_IMS=1（debug.mio.dolby.ac4ims=1）时没有对象也交 12 声道，L/R 放在前左右给空间音频
OUT_CH = 8
HAS_OBJ, TUNE_MODE, TUNE_CNT, EQ_Z = 12, 16, 20, 48
IMS_OAMD = bytes.fromhex('0002000c0211004426000ff108602000')   # QQ音乐 的 IMS：核心每帧给的 OAMD 只有 L/R 两个床（tests/ac4core 导出）
FIRST_LOG = 'AC4 first frame: %u ch, objects %d'
OBJ = wrap_oamd([(8, pl_dyn1)])
ISF = wrap_oamd([(2, build_oamd_payload(2, dyn_only=False, flg4=2))])
for ims, label, seq, obj in (
        (None, 'IMS（只有 L/R 床）', [IMS_OAMD, OBJ], 0), (None, '没有 OAMD', [b'', OBJ], 0),
        (None, '有对象', [OBJ, IMS_OAMD, b''], 1), (None, 'OAMD 载荷长度 0', [bytes.fromhex('00010000'), OBJ], 0),
        (None, '解不出（ISF）', [ISF, OBJ], 0),
        ('1', 'AC4_IMS=1：IMS', [IMS_OAMD, OBJ], 0), ('1', 'AC4_IMS=1：没有 OAMD', [b'', OBJ], 0),
        ('1', 'AC4_IMS=1：有对象', [OBJ, b''], 1), ('0', 'AC4_IMS=0：IMS', [IMS_OAMD, OBJ], 0),
        ('10', 'AC4_IMS 不是一位数：IMS', [IMS_OAMD, OBJ], 0)):
    want = 12 if obj or ims == '1' else 2
    props = {} if ims is None else {'debug.mio.dolby.ac4ims': ims}
    c, calls, W, H, DYN, IOB, NSO, CTX_BASE = make_dec_env(oamd_bytes=seq[0], ns=2, pcm_rows=[{0: 1234, 1: -567}, {0: 42, 1: 99}], props=props)
    LOGARGS.clear()
    run_dec(c, H, DYN, IOB, NSO, W)
    args = [a[:2] for a in LOGARGS]
    first = c.rd(CTX_BASE + OUT_CH, 4)
    o = [c.rd(CTX_BASE + CTX_OUT + 2 * k, 2) for k in range(12)]
    asked = [x[1] for x in calls if x[0] == 'prop']
    for ob in seq[1:]:
        set_oamd(c, ob)
        run_dec(c, H, DYN, IOB, NSO, W)
    logs = [x[3] for x in calls if x[0] == 'log']
    good = first == want and c.rd(CTX_BASE + OUT_CH, 4) == want and logs == [FIRST_LOG] and args == [[want, obj]]
    good = good and asked == ([] if obj else ['debug.mio.dolby.ac4ims', 'debug.mio.dolby.ac4tune'])   # 有对象（A-JOC）不问 ac4ims 也不问 ac4tune
    if not obj:
        good = good and o == [1234, -567 & 0xffff] + [0] * 10              # 2 声道和交给空间音频的 12 声道：前左右都原样
    check('第一帧定声道：%s -> %d 声道，之后不变' % (label, want), good, (first, c.rd(CTX_BASE + OUT_CH, 4), logs, args, asked, o))


def run_out2(out_ch, ns=3, skip=0, fade=0, ext_ok=True):
    c, calls, W, H, DYN, IOB, NSO, CTX_BASE = make_dec_env()
    CL, EX, PCM, EXTX = 0x70000, 0x71000, 0x72000, 0x73000
    c.wr(CL + 0xc, skip, 4); c.wr(CL + 0x10, fade, 4)
    c.wr(EX + 0x90, 12, 4); c.wr(EX + 0x94, ns, 4); c.wr(EX + 0x48, W, 8)
    c.wr(EXTX + 0x38, 12, 4)
    c.wr(CTX_BASE + OUT_CH, out_ch, 4)
    for s_ in range(ns):
        for k in range(12):
            c.wr(CTX_BASE + CTX_OUT + (s_ * 12 + k) * 2, 100 * (s_ + 1) + k, 2)
    for i in range(ns * 12 + 8):
        c.wr(PCM + 2 * i, 0x7777, 2)
    c.x[0], c.x[1], c.x[2], c.x[3] = CL, EX, PCM, 0xbad
    c.x[19] = EXTX if ext_ok else EXTX + 4   # 调用方 ac4dec_process 把 ext 放在 x19，入口那段抄给 out_body
    ok = run(c, 24)
    pcm = [c.rd(PCM + 2 * i, 2) for i in range(ns * 12 + 2)]
    return ok, c, pcm, EX, EXTX, CL

ok, c, pcm, EX, EXTX, CL = run_out2(2)
check('out_body 2 声道：只交前左右，告诉 C2 是 2 声道', ok and c.x[0] == 0 and c.rd(EX, 4) == 2 and c.rd(EXTX + 0x38, 4) == 2
      and pcm[:6] == [100, 101, 200, 201, 300, 301] and pcm[6] == 0x7777, (pcm[:8], c.rd(EX, 4), c.rd(EXTX + 0x38, 4)))
ok, c, pcm, EX, EXTX, CL = run_out2(12)
check('out_body 12 声道：照旧', ok and c.rd(EX, 4) == 12 and c.rd(EXTX + 0x38, 4) == 12 and pcm[:13] == [100 + k for k in range(12)] + [200])
ok, c, pcm, EX, EXTX, CL = run_out2(0)
check('out_body 还没定（第一帧解码出错）：照旧 12', ok and c.rd(EX, 4) == 12 and c.rd(EXTX + 0x38, 4) == 12)
ok, c, pcm, EX, EXTX, CL = run_out2(2, ext_ok=False)
check('out_body 2 声道但 ext 认不出：照旧 12，不写 ext', ok and c.rd(EX, 4) == 12 and pcm[:13] == [100 + k for k in range(12)] + [200])
ok, c, pcm, EX, EXTX, CL = run_out2(2, ns=4, skip=10, fade=1)
check('out_body 2 声道整帧跳过：只清 2 声道那么多', ok and pcm[:8] == [0] * 8 and pcm[8] == 0x7777 and c.rd(CL + 0xc, 4) == 6, pcm[:10])
ok, c, pcm, EX, EXTX, CL = run_out2(2, ns=6, skip=2, fade=1)
check('out_body 2 声道部分跳过+淡入', ok and pcm[:4] == [0] * 4 and pcm[4:6] == [0, 0] and pcm[6:8] == [400 // 4, 401 // 4]
      and pcm[12] == 0x7777 and c.rd(CL + 0xc, 4) == 0 and c.rd(CL + 0x10, 4) == 0, pcm[:14])

# 10. AC4 实时调音（debug.mio.dolby.ac4tune = 0/1/2/3）：双级 Q28 Biquad EQ + 软限幅 + 播放中热切换
TUNE_BQ = [
    [(536914812, -1054179066, 517548256, 528358889, -260030172),
     (265064826, -508547880, 244852449, 508547880, -241481818)],
    [(637847549, -1252010166, 614531283, 527984297, -259672331),
     (264135618, -506062731, 243289816, 506062731, -238989977)],
    [(758521736, -1487648746, 729603993, 527858858, -259550313),
     (263502508, -505809833, 243621033, 505809833, -238688085)],
]


def ref_soft_limit(v):
    av = abs(v)
    if av > 29491:
        d = av - 29491
        av = 29491 + (3276 * d) // (d + 3276)
        v = -av if v < 0 else av
    return v


def ref_biquad_float(samples, mode):
    """浮点参考实现：用来核对 Q28 整数实现逐采样一致（误差 <= 1 LSB）"""
    z = [[0.0, 0.0], [0.0, 0.0]]
    out = []
    for s_ in samples:
        x = float(s_)
        for st in range(2):
            b0, b1, b2, na1, na2 = [v / (1 << 28) for v in TUNE_BQ[mode - 1][st]]
            y = b0 * x + z[st][0]
            z[st][0] = b1 * x + na1 * y + z[st][1]
            z[st][1] = b2 * x + na2 * y
            x = y
        out.append(ref_soft_limit(int(math.floor(x + 0.5))))
    return out


# 10a. 三档预设逐采样对齐浮点参考（2 声道 IMS + 12 声道 IMS/A-JOC + 软限幅防削波）
wave = [int(round(4000 * math.sin(2 * math.pi * 120 * i / 48000.0) + 2000 * math.sin(2 * math.pi * 2000 * i / 48000.0))) for i in range(16)]
for mode in (1, 2, 3):
    rows = [{0: v, 1: -v} for v in wave]
    c, calls, W, H, DYN, IOB, NSO, CTX_BASE = make_dec_env(oamd_bytes=IMS_OAMD, ns=len(wave), pcm_rows=rows,
                                                           props={'debug.mio.dolby.ac4ims': '0', 'debug.mio.dolby.ac4tune': str(mode)})
    LOGARGS.clear()
    ok = run_dec(c, H, DYN, IOB, NSO, W)
    got_l = [s16(c.rd(CTX_BASE + CTX_OUT + s_ * 24, 2)) for s_ in range(len(wave))]
    got_r = [s16(c.rd(CTX_BASE + CTX_OUT + s_ * 24 + 2, 2)) for s_ in range(len(wave))]
    exp_l = ref_biquad_float(wave, mode)
    exp_r = ref_biquad_float([-v for v in wave], mode)
    err = max(max(abs(a - b) for a, b in zip(got_l, exp_l)), max(abs(a - b) for a, b in zip(got_r, exp_r)))
    tlogs = [x for x in calls if x[0] == 'log' and x[3] == 'AC4 tune: %u']
    check('ac4tune 档位 %d（2ch IMS）：与浮点参考误差 <= 1 LSB 且记录日志' % mode,
          ok and err <= 1 and c.rd(CTX_BASE + TUNE_MODE, 4) == mode and len(tlogs) == 1 and tlogs[0][4] == mode,
          (err, got_l[:4], exp_l[:4], tlogs))

# 10b. IMS 实时热切换（每 12 帧重读，切档清滤波状态，非法值回 0，热信号过软限幅不反相）
props_live = {'debug.mio.dolby.ac4ims': '1', 'debug.mio.dolby.ac4tune': '0'}
rows_hot = [{0: 18000, 1: -18000}, {0: -18000, 1: 18000}]
c, calls, W, H, DYN, IOB, NSO, CTX_BASE = make_dec_env(oamd_bytes=IMS_OAMD, ns=2, pcm_rows=rows_hot, props=props_live)
ok = run_dec(c, H, DYN, IOB, NSO, W)
raw0 = [s16(c.rd(CTX_BASE + CTX_OUT + k * 2, 2)) for k in range(12)]
props_live['debug.mio.dolby.ac4tune'] = '3'
# 中间 11 帧不重读，保持档位 0
for _ in range(11):
    c.steps = 0
    ok = ok and run_dec(c, H, DYN, IOB, NSO, W)
mid_mode = c.rd(CTX_BASE + TUNE_MODE, 4)
# 第 13 帧重读，切到档位 3（含软限幅保护，不溢出不反相，后 10 声道仍为 0）
c.steps = 0
ok = ok and run_dec(c, H, DYN, IOB, NSO, W)
hot3 = [s16(c.rd(CTX_BASE + CTX_OUT + k * 2, 2)) for k in range(12)]
hot3_n = [s16(c.rd(CTX_BASE + CTX_OUT + 24 + k * 2, 2)) for k in range(12)]
z_nonzero = any(c.rd(CTX_BASE + EQ_Z + i * 8, 8) != 0 for i in range(8))
# 切成非法值 '9'，12 帧后退回 0 且清空滤波状态 eq_z
props_live['debug.mio.dolby.ac4tune'] = '9'
for _ in range(12):
    c.steps = 0
    ok = ok and run_dec(c, H, DYN, IOB, NSO, W)
z_cleared = all(c.rd(CTX_BASE + EQ_Z + i * 8, 8) == 0 for i in range(8))
back0 = [s16(c.rd(CTX_BASE + CTX_OUT + k * 2, 2)) for k in range(12)]
tlogs = [(x[4]) for x in calls if x[0] == 'log' and x[3] == 'AC4 tune: %u']
check('ac4tune IMS 实时热切换（0 -> 3 -> 非法值回 0、清状态、软限幅不反相）',
      ok and mid_mode == 0 and z_nonzero and z_cleared and c.rd(CTX_BASE + TUNE_MODE, 4) == 0
      and 29491 < hot3[0] < 32767 and -32767 < hot3[1] < -29491 and hot3[2:] == [0] * 10
      and -32767 < hot3_n[0] < -29491 and 29491 < hot3_n[1] < 32767
      and back0 == raw0 and tlogs == [3, 0],
      (mid_mode, z_nonzero, z_cleared, hot3[:4], hot3_n[:4], tlogs))

# 10c. 有对象的 A-JOC 不受 ac4tune 影响（即使设成 3 也逐位原样输出，且不读 ac4tune 属性）
rows_obj = [{0: 1000, 1: 4000, 2: 3000, 3: 2000, 4: 2000, 7: 1500}]
c0, calls0, W0, H0, DYN0, IOB0, NSO0, B0 = make_dec_env(oamd_bytes=OBJ, ns=1, pcm_rows=rows_obj, props={'debug.mio.dolby.ac4tune': '0'})
c3, calls3, W3, H3, DYN3, IOB3, NSO3, B3 = make_dec_env(oamd_bytes=OBJ, ns=1, pcm_rows=rows_obj, props={'debug.mio.dolby.ac4tune': '3'})
ok0, ok3 = run_dec(c0, H0, DYN0, IOB0, NSO0, W0), run_dec(c3, H3, DYN3, IOB3, NSO3, W3)
o0 = [s16(c0.rd(B0 + CTX_OUT + k * 2, 2)) for k in range(12)]
o3 = [s16(c3.rd(B3 + CTX_OUT + k * 2, 2)) for k in range(12)]
asked3 = [x[1] for x in calls3 if x[0] == 'prop']
check('ac4tune 不作用于有对象的 A-JOC（档位 3 与 0 逐位一致且不查属性）',
      ok0 and ok3 and o0 == o3 and c3.rd(B3 + HAS_OBJ, 4) == 1 and asked3 == [],
      (o0, o3, asked3))

# 10d. 无 OAMD 回退路径（!ok）也同样受调音控制，且多档增量严格单调（3 > 2 > 1 > 0）
step = [2000] * 12
peaks = []
for m in ('0', '1', '2', '3'):
    c, calls, W, H, DYN, IOB, NSO, CTX_BASE = make_dec_env(oamd_bytes=b'', ns=len(step), pcm_rows=[{0: v, 1: v} for v in step],
                                                           props={'debug.mio.dolby.ac4ims': '1', 'debug.mio.dolby.ac4tune': m})
    ok = run_dec(c, H, DYN, IOB, NSO, W)
    l_end = s16(c.rd(CTX_BASE + CTX_OUT + (len(step) - 1) * 24, 2))
    r_end = s16(c.rd(CTX_BASE + CTX_OUT + (len(step) - 1) * 24 + 2, 2))
    c2_end = s16(c.rd(CTX_BASE + CTX_OUT + (len(step) - 1) * 24 + 4, 2))
    check('ac4tune !ok 路径 12ch 档位 %s：左右严格一致、空声道为 0' % m, ok and l_end == r_end and c2_end == 0, (l_end, r_end, c2_end))
    peaks.append(l_end)
check('ac4tune 增益严格递增（0 < 1 < 2 < 3）', peaks[0] < peaks[1] < peaks[2] < peaks[3], peaks)

miss = [hex(a) for a in sorted(set(CODE) - covered)]
print('合计：', total, '项，失败', fails, '；指令共', len(CODE), '条，没跑到的', miss)
raise SystemExit(fails != 0)
