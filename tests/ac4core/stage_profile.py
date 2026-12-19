#!/usr/bin/env python3
"""分阶段计时：包装 render_714 的热点函数，测 rust 后端耗时分布。"""
import os, sys, time
from pathlib import Path
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import render_714 as R

# 复用 bench_speed 的合成素材与 monkeypatch
src = (HERE / "bench_speed.py").read_text().split("def bench(")[0]
exec(compile(src, "bench_speed.py", "exec"))

# 计时累加器
acc = {"gains": 0.0, "gains_n": 0, "static": 0.0, "static_n": 0,
       "ramp": 0.0, "ramp_n": 0, "write": 0.0, "readparse": 0.0}

# 包装 compute_object_gains
_orig_gains = R.compute_object_gains
def w_gains(blk):
    t = time.perf_counter()
    r = _orig_gains(blk)
    acc["gains"] += time.perf_counter() - t
    acc["gains_n"] += 1
    return r
R.compute_object_gains = w_gains

# 包装 rust Ac4Mixer 方法：在 render_714 内部通过 mixer 实例调用，
# 需在 _load_mixer 返回的实例上打点。改为包装类方法。
_orig_load = R._load_mixer
def w_load(backend):
    m = _orig_load(backend)
    if backend == "rust":
        cls = m.Ac4Mixer
        if not getattr(cls, "_prof_wrapped", False):
            os_attr = cls.mix_static_segment
            or_attr = cls.mix_ramp_segment
            def ws(self, routes, start, end):
                t = time.perf_counter()
                r = os_attr(self, routes, start, end)
                acc["static"] += time.perf_counter() - t
                acc["static_n"] += 1
                return r
            def wr(self, objs, start, end, dur):
                t = time.perf_counter()
                r = or_attr(self, objs, start, end, dur)
                acc["ramp"] += time.perf_counter() - t
                acc["ramp_n"] += 1
                return r
            cls.mix_static_segment = ws
            cls.mix_ramp_segment = wr
            cls._prof_wrapped = True
    return m
R._load_mixer = w_load

_orig_write = R.write_wav_714
def w_write(*a, **k):
    t = time.perf_counter()
    r = _orig_write(*a, **k)
    acc["write"] += time.perf_counter() - t
    return r
R.write_wav_714 = w_write

# 计时总渲染
t0 = time.perf_counter()
R.render_714(Path("x.wav"), Path("x.oamd"), HERE / "_stage.wav", None, "rust")
total = time.perf_counter() - t0

print("=" * 60)
print(f"rust 后端总耗时: {total*1000:.1f} ms")
print("-" * 60)
print(f"compute_object_gains: {acc['gains']*1000:8.1f} ms  ({acc['gains_n']} 次)")
print(f"mix_static_segment : {acc['static']*1000:8.1f} ms  ({acc['static_n']} 次)")
print(f"mix_ramp_segment   : {acc['ramp']*1000:8.1f} ms  ({acc['ramp_n']} 次)")
print(f"write_wav_714      : {acc['write']*1000:8.1f} ms")
accounted = acc["gains"] + acc["static"] + acc["ramp"] + acc["write"]
print(f"已计入合计          : {accounted*1000:8.1f} ms")
print(f"其余(主循环/routes/其他): {(total-accounted)*1000:8.1f} ms")
print("=" * 60)
