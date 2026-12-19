"""AC4 7.1.4 采样渲染内核（从 tests/ac4core/render_714.py 抽取的纯函数）。

这两个函数是 render_714() 中最热的采样混合循环，无 I/O、无全局状态，
可直接被 rust-anything 桥接为 PyO3 扩展。字节一致性要求：
  - Python round() 是 half-to-even（banker's rounding），Rust 端必须复刻；
  - 削波边界 >32767 / <-32768，且各计一次 clip_count。
返回值为 out_i16 片段（start*12 .. end*12 顺序）与 clip_count。
"""

def mix_static_segment(
    pcm_in: list[int],
    in_ch: int,
    routes: list[tuple[int, int, float]],
    start: int,
    end: int,
) -> tuple[list[int], int]:
    """静态段：稀疏路由累加 -> half-even 量化 -> 削波。"""
    out: list[int] = []
    clip_count = 0
    for s in range(start, end):
        in_base = s * in_ch
        acc = [0.0] * 12
        for oi, k, g in routes:
            acc[k] += pcm_in[in_base + oi] * g
        for k in range(12):
            v = int(round(acc[k]))
            if v > 32767:
                v = 32767
                clip_count += 1
            elif v < -32768:
                v = -32768
                clip_count += 1
            out.append(v)
    return out, clip_count


def mix_ramp_segment(
    pcm_in: list[int],
    in_ch: int,
    active_objs: list[tuple[int, list[float], list[float]]],
    start: int,
    end: int,
    ramp_dur: int,
) -> tuple[list[int], int]:
    """ramp 段：逐采样插值增益 -> 累加 -> half-even 量化 -> 削波。"""
    out: list[int] = []
    clip_count = 0
    inv_ramp = 1.0 / float(ramp_dur)
    for idx_in_seg, s in enumerate(range(start, end)):
        alpha = min(1.0, (idx_in_seg + 1) * inv_ramp)
        one_m = 1.0 - alpha
        in_base = s * in_ch
        acc = [0.0] * 12
        for oi, pg, tg in active_objs:
            xv = pcm_in[in_base + oi]
            if xv:
                for k in range(12):
                    g = pg[k] * one_m + tg[k] * alpha
                    if g:
                        acc[k] += xv * g
        for k in range(12):
            v = int(round(acc[k]))
            if v > 32767:
                v = 32767
                clip_count += 1
            elif v < -32768:
                v = -32768
                clip_count += 1
            out.append(v)
    return out, clip_count
