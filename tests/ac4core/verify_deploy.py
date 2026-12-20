#!/usr/bin/env python3
"""部署验证：合成帧注入真实 render_714 渲染主体，四后端逐字节 A/B。

不依赖真实 WAV/OAMD 文件（OAMD 是复杂 BitReader 二进制格式），
通过 monkeypatch read_wav/parse_oamd_file 注入合成素材，覆盖：
  - 静态段（单/多对象、bed 映射）
  - ramp 段（prev_gains != target_gains，ramp_dur>0）
  - mode 切换（seg0 先拷 prev_gains）
  - 削波（+40dB 大增益）
  - 空 elem1（沿用 prev_gains）
  - 多块帧（blk_starts 分段）
python/rust/rust2/rust3 四后端在独立子进程运行（PYTHONPATH 隔离，
避免两个同名 ac4_mix_rs 包冲突），对比最终 WAV 字节 + clip_count，必须完全一致。
父进程构造合成素材并 monkeypatch 后，通过 --child <backend> 复用同一脚本渲染，
子进程输出 @@ 前缀的 JSON 结果供父进程收集。
"""
import array
import contextlib
import hashlib
import io
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import render_714 as R

SR = 48000
IN_CH = 2
N = 448  # 7 帧 * 64 采样


def bed_blk(bed: str, gain_db: float = 0.0, active: bool = True) -> dict:
    return {"active": active, "is_dyn": False, "basic": {"gain_db": gain_db}, "bed": bed}


def make_frame(ns, oc, blocks, prog_flag=False, bed_chans=None, elem=True) -> dict:
    """blocks: [{"block_offset_factor": f, "ramp_dur": r, "gains": [blk_oi0, ...]}]."""
    if bed_chans is None:
        bed_chans = []
    pa = {"b_dyn_object_only_program": prog_flag, "bed_channels": bed_chans}
    if not elem:
        return {
            "ns": ns,
            "payloads": [{"object_count": oc, "program_assignment": pa, "elements": []}],
        }
    upd = {
        "num_blocks": len(blocks),
        "sample_offset": 0,
        "blocks": [
            {"block_offset_factor": b["block_offset_factor"], "ramp_dur": b["ramp_dur"]}
            for b in blocks
        ],
    }
    objects = [[b["gains"][oi] for b in blocks] for oi in range(oc)]
    parsed = {"update_info": upd, "objects": objects}
    return {
        "ns": ns,
        "payloads": [
            {
                "object_count": oc,
                "program_assignment": pa,
                "elements": [{"id": 1, "parsed": parsed}],
            }
        ],
    }


frames = [
    # f0 静态：2 对象 bed L/R，0-64
    make_frame(64, 2, [{"block_offset_factor": 2, "ramp_dur": 0,
                        "gains": [bed_blk("L"), bed_blk("R")]}], bed_chans=["L", "R"]),
    # f1 ramp：target 换成 C/LFE，pg!=tg，ramp_dur=32，mode 不变
    make_frame(64, 2, [{"block_offset_factor": 2, "ramp_dur": 32,
                        "gains": [bed_blk("C"), bed_blk("LFE")]}], bed_chans=["L", "R"]),
    # f2 mode 切换：prog_flag=True + bed 变 Ls/Rs，seg0 先拷 prev_gains
    make_frame(64, 2, [{"block_offset_factor": 2, "ramp_dur": 0,
                        "gains": [bed_blk("Ls"), bed_blk("Rs")]}],
               prog_flag=True, bed_chans=["Ls", "Rs"]),
    # f3 削波：C 道 +40dB，pcm 大幅值 -> clip
    make_frame(64, 2, [{"block_offset_factor": 2, "ramp_dur": 0,
                        "gains": [bed_blk("C", 40.0), bed_blk("C", 40.0)]}],
               prog_flag=True, bed_chans=["Ls", "Rs"]),
    # f4 空 elem1：沿用 prev_gains
    make_frame(64, 2, [], prog_flag=True, bed_chans=["Ls", "Rs"], elem=False),
    # f5 多块帧：blk_starts=[0,32]，段0 静态 + 段1 ramp
    make_frame(64, 2, [
        {"block_offset_factor": 1, "ramp_dur": 0,
         "gains": [bed_blk("L"), bed_blk("R")]},
        {"block_offset_factor": 1, "ramp_dur": 16,
         "gains": [bed_blk("Tfl"), bed_blk("Tfr")]},
    ], prog_flag=True, bed_chans=["Ls", "Rs"]),
    # f6 收尾静态：回到 bed C
    make_frame(64, 2, [{"block_offset_factor": 2, "ramp_dur": 0,
                        "gains": [bed_blk("C", -6.0), bed_blk("C", -6.0)]}],
               prog_flag=True, bed_chans=["Ls", "Rs"]),
]

# 合成 PCM：交替大幅值（覆盖削波与 round 边界），第二声道另一相位
pcm = array.array("h")
for i in range(N):
    pcm.append(30000 if i % 2 == 0 else -30001)
    pcm.append(12000 if i % 3 == 0 else -8000)

# monkeypatch 文件 I/O，注入合成素材；write_wav_714 保持真实
R.read_wav = lambda path: (SR, IN_CH, pcm)
R.parse_oamd_file = lambda path: frames


def render_one(backend: str) -> dict:
    """在当前（已由父进程设好 PYTHONPATH 的）子进程里渲染一次，返回结果字典。"""
    out = HERE / f"_verify_{backend}.wav"
    t0 = time.perf_counter()
    buf = io.StringIO()
    with contextlib.redirect_stdout(buf):
        R.render_714(Path("synth.wav"), Path("synth.oamd"), out, None, backend)
    dt = time.perf_counter() - t0
    log = buf.getvalue()
    m = re.search(r"削波=(\d+)", log)
    clip = int(m.group(1)) if m else -1
    b = out.read_bytes()
    return {
        "backend": backend,
        "len": len(b),
        "sha256": hashlib.sha256(b).hexdigest(),
        "hex": b.hex(),
        "clip": clip,
        "ms": round(dt * 1000, 2),
    }


REPO = HERE.parents[2]  # tests/ac4core -> parents[0]=ac4core [1]=tests [2]=repo
BACKEND_PATH = {
    "python": str(REPO / "rust_bridge"),
    "rust": str(REPO / "rust_bridge" / "rust" / "ac4_mix_rs" / "python"),
    "rust2": str(REPO / "rust_bridge" / "rust" / "ac4_mix_rs" / "python"),
    "rust3": str(REPO / "rust_bridge" / "rust" / "ac4_py" / "python"),
}
BACKENDS = ("python", "rust", "rust2", "rust3")


def child_main(backend: str):
    result = render_one(backend)
    print("@@" + json.dumps(result))
    sys.exit(0)


def parent_main():
    print("=" * 60)
    print(f"部署验证：合成 {len(frames)} 帧 / {N} 采样 / {IN_CH}ch -> 12ch")
    print("=" * 60)
    results = {}
    for b in BACKENDS:
        env = os.environ.copy()
        env["PYTHONPATH"] = BACKEND_PATH[b] + os.pathsep + env.get("PYTHONPATH", "")
        r = subprocess.run(
            [sys.executable, str(HERE / "verify_deploy.py"), "--child", b],
            capture_output=True, text=True, env=env,
        )
        line = next((x for x in r.stdout.splitlines() if x.startswith("@@")), None)
        if not line:
            print(f"CHILD FAIL [{b}] rc={r.returncode}")
            print(r.stdout[-1000:])
            print(r.stderr[-1000:])
            sys.exit(2)
        results[b] = json.loads(line[2:])
        v = results[b]
        print(f"{b:7s} WAV: {v['len']:6d} bytes  sha256={v['sha256'][:12]}...  clip={v['clip']}  {v['ms']:.1f} ms")

    print("=" * 60)
    base = results["rust2"]
    diffs = []
    for b in BACKENDS:
        v = results[b]
        if v["len"] != base["len"]:
            diffs.append(f"{b}: len {v['len']} != rust2 {base['len']}")
            continue
        if v["hex"] != base["hex"]:
            off = next((i for i, (x, y) in enumerate(zip(v["hex"], base["hex"])) if x != y), 0) // 2
            diffs.append(f"{b}: first diff byte offset {off}")
        if v["clip"] != base["clip"]:
            diffs.append(f"{b}: clip {v['clip']} != rust2 {base['clip']}")
    if not diffs:
        print(f"RESULT: PASS — 四后端输出逐字节一致 ({base['len']} bytes, clip={base['clip']})")
        sys.exit(0)
    print("RESULT: FAIL")
    for d in diffs:
        print("  " + d)
    sys.exit(1)


if __name__ == "__main__":
    if len(sys.argv) >= 3 and sys.argv[1] == "--child":
        child_main(sys.argv[2])
    else:
        parent_main()
