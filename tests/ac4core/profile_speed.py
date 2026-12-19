#!/usr/bin/env python3
"""cProfile：rust 后端大批量渲染，定位 Python 侧剩余热点。"""
import cProfile, pstats, io, sys
from pathlib import Path
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import render_714 as R
# 复用 bench_speed 的合成素材与 monkeypatch（不执行其中的 bench 函数）
src = (HERE / "bench_speed.py").read_text().split("def bench(")[0]
exec(compile(src, "bench_speed.py", "exec"))
pr = cProfile.Profile()
pr.enable()
R.render_714(Path("x.wav"), Path("x.oamd"), HERE / "_prof.wav", None, "rust")
pr.disable()
s = io.StringIO()
pstats.Stats(pr, stream=s).sort_stats("cumulative").print_stats(24)
print(s.getvalue())
