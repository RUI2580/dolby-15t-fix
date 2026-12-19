#!/usr/bin/env python3
"""提速基准：大批量合成帧注入 render_714，python / rust / rust2 后端计时对比。"""
import array
import os
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import render_714 as R

# NOREPORT=1 时跳过电平诊断统计——它是 O(n) 纯诊断，不属于渲染热路径
if os.environ.get("NOREPORT"):
    R.report_levels_i16 = lambda *a, **k: (0.0, 0)

SR, IN_CH = 48000, 2
FRAME = 64
NFRAMES = 7500          # 7500 帧 * 64 = 480000 采样 = 10 秒
N = FRAME * NFRAMES

def bed(g=0.0):
    return {"active": True, "is_dyn": False, "basic": {"gain_db": g}, "bed": "L"}

def mkframe(ns, ramp):
    # 2 block / 2 object，交替静态与 ramp，放大 mix 调用次数
    blocks = [
        {"block_offset_factor": 1, "ramp_dur": 0, "gains": [bed(), bed()]},
        {"block_offset_factor": 1, "ramp_dur": ramp, "gains": [bed(3.0), bed(-3.0)]},
    ]
    upd = {"num_blocks": 2, "sample_offset": 0,
           "blocks": [{"block_offset_factor": b["block_offset_factor"], "ramp_dur": b["ramp_dur"]} for b in blocks]}
    objects = [[b["gains"][oi] for b in blocks] for oi in range(2)]
    return {"ns": ns, "payloads": [{"object_count": 2,
             "program_assignment": {"b_dyn_object_only_program": False, "bed_channels": ["L", "R"]},
             "elements": [{"id": 1, "parsed": {"update_info": upd, "objects": objects}}]}]}

frames = [mkframe(FRAME, 16 if i % 2 else 0) for i in range(NFRAMES)]
pcm = array.array("h", (30000 if i % 2 == 0 else -30001 for i in range(N * IN_CH)))

R.read_wav = lambda path: (SR, IN_CH, pcm)
R.parse_oamd_file = lambda path: frames

def bench(backend, reps=3):
    ts = []
    for _ in range(reps):
        out = HERE / f"_bench_{backend}.wav"
        t0 = time.perf_counter()
        R.render_714(Path("bench.wav"), Path("bench.oamd"), out, None, backend)
        ts.append(time.perf_counter() - t0)
    return min(ts), sum(ts) / len(ts), out.read_bytes()

print("=" * 62)
print(f"提速基准：{NFRAMES} 帧 / {N} 采样 ({N/SR:.1f}s 音频) / {IN_CH}ch -> 12ch")
print("=" * 62)
p_min, p_avg, pb = bench("python")
r_min, r_avg, rb = bench("rust")
r2_min, r2_avg, r2b = bench("rust2")
print(f"python: best {p_min*1000:8.1f} ms  avg {p_avg*1000:8.1f} ms")
print(f"rust  : best {r_min*1000:8.1f} ms  avg {r_avg*1000:8.1f} ms")
print(f"rust2 : best {r2_min*1000:8.1f} ms  avg {r2_avg*1000:8.1f} ms")
print(f"提速  : rust best {p_min/r_min:5.2f}x  avg {p_avg/r_avg:5.2f}x")
print(f"提速  : rust2 best {p_min/r2_min:5.2f}x  avg {p_avg/r2_avg:5.2f}x")
print(f"字节一致: {'PASS' if pb == rb == r2b else 'FAIL'} ({len(pb)} bytes)")
