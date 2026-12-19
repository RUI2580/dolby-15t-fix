#!/usr/bin/env python3
"""部署验证：合成帧注入真实 render_714 渲染主体，Python vs Rust 后端逐字节 A/B。

不依赖真实 WAV/OAMD 文件（OAMD 是复杂 BitReader 二进制格式），
通过 monkeypatch read_wav/parse_oamd_file 注入合成素材，覆盖：
  - 静态段（单/多对象、bed 映射）
  - ramp 段（prev_gains != target_gains，ramp_dur>0）
  - mode 切换（seg0 先拷 prev_gains）
  - 削波（+40dB 大增益）
  - 空 elem1（沿用 prev_gains）
  - 多块帧（blk_starts 分段）
两个后端跑完后对比最终 WAV 字节，必须完全一致。
"""
import array
import sys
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


def run(backend: str) -> bytes:
    out = HERE / f"_verify_{backend}.wav"
    R.render_714(Path("synth.wav"), Path("synth.oamd"), out, None, backend)
    return out.read_bytes()


print("=" * 60)
print(f"部署验证：合成 {len(frames)} 帧 / {N} 采样 / {IN_CH}ch -> 12ch")
print("=" * 60)
b_py = run("python")
b_rs = run("rust")
b_r2 = run("rust2")
print("=" * 60)
print(f"python WAV: {len(b_py)} bytes")
print(f"rust   WAV: {len(b_rs)} bytes")
print(f"rust2  WAV: {len(b_r2)} bytes")
if b_py == b_rs == b_r2:
    print(f"RESULT: PASS — 三后端输出逐字节一致 ({len(b_py)} bytes)")
else:
    diff = next(
        (i for i, (a, b, c) in enumerate(zip(b_py, b_rs, b_r2)) if not (a == b == c)),
        min(len(b_py), len(b_rs), len(b_r2)),
    )
    print(f"RESULT: FAIL — 首个差异在 offset {diff}: py={b_py[diff]:#x} rs={b_rs[diff]:#x} r2={b_r2[diff]:#x}")
    sys.exit(1)
