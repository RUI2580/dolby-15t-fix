#!/usr/bin/env python3
"""Phase 2C-3c：OLD(ac4_mix_rs) vs NEW(ac4_py) _native 双进程隔离对比，16 用例。

运行前置（两个 _native.pyd 都必须就位，否则脚本会报 import 失败而非对比失败）：
  1) 初始化 MSVC/SDK 环境（PATH/LIB/INCLUDE，见项目记忆），用
     C:\\Users\\21540\\AppData\\Local\\Python\\pythoncore-3.14-64\\python.exe 运行。
  2) cargo build --release --offline -p ac4_mix_rs
     -> 复制 target/release/ac4_mix_rs.dll 到
        rust_bridge/rust/ac4_mix_rs/python/ac4_mix_rs/_native.pyd
  3) cargo build --release --offline -p ac4_py
     -> 复制 target/release/ac4_py.dll 到
        rust_bridge/rust/ac4_py/python/ac4_mix_rs/_native.pyd
  4) python rust_bridge/rust/ac4_py/tests/parity_native.py

两个包同名 ac4_mix_rs，必须子进程 + PYTHONPATH 隔离，不能同进程 import。
Ac4Mixer 走 serde_json（list/tuple 均可）；Ac4Stream.render() 走 PyO3 原生
tuple 提取，segment/route/obj 必须是 Python tuple（传 list 会 TypeError）。
期望：cases=16 passed=16 diffs=0，退出码 0。
"""
import json
import os
import subprocess
import sys
from pathlib import Path

PY = sys.executable
REPO = str(Path(__file__).resolve().parents[4])  # ac4_py/tests -> parents[4]=repo root
OLD_PY = os.path.join(REPO, "rust_bridge", "rust", "ac4_mix_rs", "python")
NEW_PY = os.path.join(REPO, "rust_bridge", "rust", "ac4_py", "python")

WORKER = r'''
import sys, json
def enc(v):
    if isinstance(v, (bytes, bytearray)):
        return {"$hex": bytes(v).hex()}
    if isinstance(v, tuple):
        return {"$tuple": [enc(x) for x in v]}
    if isinstance(v, list):
        return [enc(x) for x in v]
    if isinstance(v, dict):
        return {str(k): enc(x) for k, x in v.items()}
    return v
def safe(fn):
    try:
        return {"ok": enc(fn())}
    except Exception as e:
        return {"err": type(e).__name__ + ": " + str(e)}
import ac4_mix_rs as m
from ac4_mix_rs import _native
pcm = [100, 200, 300, 400, 500, 600, 700, 800, 900, 1000, 1100, 1200] * 4
pcm2 = [(i * 37) % 3000 - 1500 for i in range(48)]
pcm3 = [0] * 48
routes = [[0, 0, 1.0], [1, 1, 1.0]]
objs = [[0, [1.0] * 12, [0.0] * 12]]
segs = [[0, 12, 0, routes, [], 0], [12, 24, 1, [], objs, 4]]
out = {}
# Ac4Mixer: constructor + methods, 3 normal + 3 boundary
def c1():
    x = m.Ac4Mixer(pcm, 2); return x.mix_static_segment(routes, 0, 12)
out["mixer_static"] = safe(c1)
def c1b():
    x = m.Ac4Mixer(pcm2, 2); return x.mix_static_segment(routes, 6, 24)  # different pcm/start/end
out["mixer_static2"] = safe(c1b)
def c2():
    x = m.Ac4Mixer(pcm, 2); return x.mix_ramp_segment(objs, 0, 12, 4)
out["mixer_ramp"] = safe(c2)
def c2b():
    x = m.Ac4Mixer(pcm2, 2); return x.mix_ramp_segment(objs, 6, 24, 3)  # different pcm/ramp_dur
out["mixer_ramp2"] = safe(c2b)
def c3():
    x = m.Ac4Mixer(pcm, 2); return x.render_all(24, segs)
out["mixer_render_all"] = safe(c3)
def c3b():
    x = m.Ac4Mixer(pcm3, 2); return x.render_all(24, segs)  # different (zero) pcm
out["mixer_render_all2"] = safe(c3b)
def c4():
    x = m.Ac4Mixer(pcm, 2); return x.mix_static_segment(routes, 12, 12)  # empty start>=end
out["mixer_empty"] = safe(c4)
def c5():
    x = m.Ac4Mixer(pcm, 2); return x.mix_ramp_segment(objs, 0, 12, 0)   # ramp_dur=0
out["mixer_ramp0"] = safe(c5)
def c6():
    x = m.Ac4Mixer(pcm, 2); return x.mix_static_segment([[999, 0, 1.0]], 0, 12)  # out of range oi
out["mixer_oob"] = safe(c6)
def c7():
    x = m.Ac4Mixer(pcm, 2); return x.mix_ramp_segment(objs, 30, 12, 4)   # start>end
out["mixer_start_gt_end"] = safe(c7)
# Ac4Stream: constructor + render + finish, 2 normal + 2 boundary
# render() uses native tuple extraction: every segment/route/obj MUST be a tuple, not list.
troutes = ((0, 0, 1.0), (1, 1, 1.0))
tobjs = ((0, (1.0,) * 12, (0.0,) * 12),)
tsegs = ((0, 12, 0, troutes, (), 0), (12, 24, 1, (), tobjs, 4))
def s1():
    x = _native.Ac4Stream(pcm, 2, 24); clip = x.render(tsegs); b, c = x.finish()
    return {"render_clip": clip, "bytes_len": len(b), "bytes_head": b[:24].hex(), "finish_clip": c}
out["stream_basic"] = safe(s1)
def s2():
    x = _native.Ac4Stream(pcm, 2, 24); clip = x.render(((0, 12, 0, troutes, (), 0),)); b, c = x.finish()
    return {"render_clip": clip, "bytes_len": len(b), "bytes_head": b[:24].hex(), "finish_clip": c}
out["stream_static"] = safe(s2)
def s3():
    x = _native.Ac4Stream(pcm, 2, 24); clip = x.render(((0, 12, 1, (), tobjs, 0),)); b, c = x.finish()  # ramp_dur=0
    return {"render_clip": clip, "bytes_len": len(b), "bytes_head": b[:24].hex(), "finish_clip": c}
out["stream_ramp0"] = safe(s3)
def s4():
    x = _native.Ac4Stream(pcm, 2, 24); clip = x.render(()); b, c = x.finish()  # empty
    return {"render_clip": clip, "bytes_len": len(b), "bytes_head": b[:24].hex(), "finish_clip": c}
out["stream_empty"] = safe(s4)
def s5():
    x = _native.Ac4Stream(pcm2, 2, 24); clip = x.render(tsegs); b, c = x.finish()
    return {"render_clip": clip, "bytes_len": len(b), "bytes_head": b[:24].hex(), "finish_clip": c}
out["stream_diff_pcm"] = safe(s5)
def s6():
    x = _native.Ac4Stream(pcm, 2, 24)
    try:
        x.render(tsegs); x.finish(); x.render(tsegs)  # second render after finish
        return {"ok": "no error"}
    except Exception as e:
        return {"err_after_finish": type(e).__name__ + ": " + str(e)}
out["stream_render_after_finish"] = safe(s6)
print(json.dumps(out, sort_keys=True))
'''


def run(pypath):
    env = os.environ.copy()
    env["PYTHONPATH"] = pypath
    env.pop("RUST_ANYTHING_PYTHON", None)
    r = subprocess.run([PY, "-c", WORKER], capture_output=True, text=True, env=env)
    if r.returncode != 0:
        return {"WORKER_FAILED": r.returncode, "stderr": r.stderr[-3000:], "stdout": r.stdout[-3000:]}
    lines = [x for x in r.stdout.strip().splitlines() if x.startswith("{")]
    return json.loads(lines[-1])


old = run(OLD_PY)
new = run(NEW_PY)
print("=== OLD (_native from ac4_mix_rs) ===")
print(json.dumps(old, ensure_ascii=False, sort_keys=True)[:3000])
print("=== NEW (_native from ac4_py) ===")
print(json.dumps(new, ensure_ascii=False, sort_keys=True)[:3000])
print("=== COMPARE ===")
if "WORKER_FAILED" in old or "WORKER_FAILED" in new:
    print("RESULT: WORKER_FAILED - see above; 确认两个 _native.pyd 已就位")
    sys.exit(2)
keys = sorted(set(old) | set(new))
passed = 0
diffs = []
for k in keys:
    if old.get(k) == new.get(k):
        passed += 1
    else:
        diffs.append({"case": k, "old": old.get(k), "new": new.get(k)})
print("cases=%d passed=%d diffs=%d" % (len(keys), passed, len(diffs)))
for d in diffs:
    print("DIFF", json.dumps(d, ensure_ascii=False)[:1200])
if passed != 16 or diffs:
    print("RESULT: FAIL — 要求 16/16")
    sys.exit(1)
print("RESULT: PASS — 16/16")
sys.exit(0)
