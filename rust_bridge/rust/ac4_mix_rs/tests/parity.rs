//! 阶段 2B-2 等价对拍：port.rs 原实现 vs ac4_tools::ac4_mix 迁移实现。
//!
//! 单向 dev-dependency（ac4_mix_rs -> ac4_tools），避免循环依赖。
//! 对三个快速内核逐一喂入固定/边界输入，断言 i16 输出缓冲与 clip_count
//! 完全一致；错误分支连错误字符串都要求一致。

use ac4_mix_rs::port as old;
use ac4_tools::ac4_mix as new;

fn assert_same(ra: Result<i64, String>, rb: Result<i64, String>, a: &[i16], b: &[i16]) {
    match (ra, rb) {
        (Ok(x), Ok(y)) => {
            assert_eq!(x, y, "clip_count 不一致");
            assert_eq!(a, b, "i16 输出缓冲不一致");
        }
        (Err(x), Err(y)) => assert_eq!(x, y, "错误字符串不一致"),
        (Ok(x), Err(y)) => panic!("原实现 Ok({x}) 但迁移实现 Err({y})"),
        (Err(x), Ok(y)) => panic!("原实现 Err({x}) 但迁移实现 Ok({y})"),
    }
}

fn run_static(pcm: &[i64], in_ch: i64, routes: &[old::FastRoute], start: i64, end: i64, n: usize) {
    let mut a = vec![0i16; n];
    let mut b = vec![0i16; n];
    let ra = old::mix_static_fast(pcm, in_ch, routes, start, end, &mut a);
    let rb = new::mix_static_fast(pcm, in_ch, routes, start, end, &mut b);
    assert_same(ra, rb, &a, &b);
}

#[allow(clippy::too_many_arguments)]
fn run_ramp(
    pcm: &[i64],
    in_ch: i64,
    objs: &[old::FastObj],
    start: i64,
    end: i64,
    ramp_dur: i64,
    n: usize,
) {
    let mut a = vec![0i16; n];
    let mut b = vec![0i16; n];
    let ra = old::mix_ramp_fast(pcm, in_ch, objs, start, end, ramp_dur, &mut a);
    let rb = new::mix_ramp_fast(pcm, in_ch, objs, start, end, ramp_dur, &mut b);
    assert_same(ra, rb, &a, &b);
}

fn run_render(pcm: &[i64], in_ch: i64, segs: &[old::FastSegment], n: usize) {
    let mut a = vec![0i16; n];
    let mut b = vec![0i16; n];
    let ra = old::render_segments_fast(pcm, in_ch, &mut a, segs);
    let rb = new::render_segments_fast(pcm, in_ch, &mut b, segs);
    assert_same(ra, rb, &a, &b);
}

#[test]
fn static_parity_12_cases() {
    run_static(
        &[100, 200, 300, 400],
        2,
        &[(0, 0, 1.0), (1, 1, 1.0)],
        0,
        2,
        24,
    ); // 1 普通
    run_static(&[100], 1, &[(999, 0, 1.0)], 5, 5, 12); // 2 空段，越界 oi 短路不触碰
    run_static(&[100], 1, &[(0, 0, 1.0)], 3, 1, 12); // 3 start>end
    run_static(&[100], 1, &[(0, 0, 1.0)], 0, 1, 6); // 4 输出越界
    run_static(&[100], 1, &[(999, 0, 1.0)], 0, 1, 12); // 5 输入越界
    run_static(&[100], 1, &[(0, 0, 0.0)], 0, 1, 12); // 6 零增益
    run_static(&[-100], 1, &[(0, 0, 1.0)], 0, 1, 12); // 7 负样本
    run_static(&[100], 1, &[(0, 12, 1.0)], 0, 1, 12); // 8 k>=12 忽略
    run_static(&[1], 1, &[(0, 0, 0.5)], 0, 1, 12); // 9 半偶舍入 0.5->0
    run_static(&[3], 1, &[(0, 0, 0.5)], 0, 1, 12); // 10 1.5->2
    run_static(&[40000], 1, &[(0, 0, 1.0)], 0, 1, 12); // 11 上裁剪
    run_static(&[-40000], 1, &[(0, 0, 1.0)], 0, 1, 12); // 12 下裁剪
}

#[test]
fn ramp_parity_8_cases() {
    run_ramp(&[100], 1, &[], 5, 5, 0, 12); // 13 ramp_dur=0 先报错
    run_ramp(
        &[1000, 1000],
        1,
        &[(0, vec![1.0; 12], vec![0.0; 12])],
        0,
        2,
        2,
        24,
    ); // 14 正常插值
    run_ramp(
        &[100],
        1,
        &[(999, vec![1.0; 12], vec![0.0; 12])],
        0,
        1,
        2,
        12,
    ); // 15 输入越界
    run_ramp(&[100], 1, &[(0, vec![1.0; 12], vec![0.0; 12])], 0, 1, 2, 6); // 16 输出越界
    run_ramp(&[100], 1, &[(0, vec![1.0; 12], vec![0.0; 12])], 5, 5, 2, 12); // 17 空段短路
    run_ramp(
        &[0, 0],
        1,
        &[(0, vec![1.0; 12], vec![0.0; 12])],
        0,
        2,
        2,
        24,
    ); // 18 xv=0 跳过
    run_ramp(
        &[1000, 1000],
        1,
        &[(0, vec![1.0; 12], vec![0.0; 12])],
        0,
        2,
        1,
        24,
    ); // 19 alpha clamp 到 1.0
    run_ramp(
        &[1000],
        1,
        &[(0, vec![1.0, 2.0], vec![0.0, 0.0])],
        0,
        1,
        3,
        12,
    ); // 20 增益向量短于 12
}

#[test]
fn render_parity_4_cases() {
    run_render(
        &[100, 200],
        1,
        &[
            (0, 1, 0, vec![(0, 0, 1.0)], vec![], 0),
            (1, 2, 1, vec![], vec![(0, vec![1.0; 12], vec![0.0; 12])], 2),
        ],
        24,
    ); // 21 多段混合
    run_render(
        &[40000, 40000],
        1,
        &[
            (0, 1, 0, vec![(0, 0, 1.0)], vec![], 0),
            (1, 2, 0, vec![(0, 0, 1.0)], vec![], 0),
        ],
        24,
    ); // 22 clip_count 累计
    run_render(
        &[100],
        1,
        &[
            (0, 1, 0, vec![(0, 0, 1.0)], vec![], 0),
            (5, 5, 0, vec![(999, 0, 1.0)], vec![], 0),
        ],
        12,
    ); // 23 段内 start>=end 跳过
    run_render(&[100], 1, &[(0, 1, 0, vec![(999, 0, 1.0)], vec![], 0)], 12); // 24 段错误传播
}

// ---- 阶段 2C-1: json 段函数对拍（Value 完全一致） --------------------------

use serde_json::{Value, json};

fn assert_same_value(ra: Result<Value, String>, rb: Result<Value, String>, tag: &str) {
    match (ra, rb) {
        (Ok(x), Ok(y)) => assert_eq!(x, y, "{tag}: Value 不一致"),
        (Err(x), Err(y)) => assert_eq!(x, y, "{tag}: 错误字符串不一致"),
        (Ok(x), Err(y)) => panic!("{tag}: 原实现 Ok({x}) 但迁移实现 Err({y})"),
        (Err(x), Ok(y)) => panic!("{tag}: 原实现 Err({x}) 但迁移实现 Ok({y})"),
    }
}

fn jstatic(pcm: &[i64], in_ch: i64, routes: Value, s: i64, e: i64) {
    assert_same_value(
        old::mix_static_segment(pcm.to_vec(), in_ch, routes.clone(), s, e),
        new::mix_static_segment(pcm.to_vec(), in_ch, routes.clone(), s, e),
        "mix_static_segment",
    );
    assert_same_value(
        old::mix_static_prepared(pcm, in_ch, &routes, s, e),
        new::mix_static_prepared(pcm, in_ch, &routes, s, e),
        "mix_static_prepared",
    );
}

fn jramp(pcm: &[i64], in_ch: i64, objs: Value, s: i64, e: i64, dur: i64) {
    assert_same_value(
        old::mix_ramp_segment(pcm.to_vec(), in_ch, objs.clone(), s, e, dur),
        new::mix_ramp_segment(pcm.to_vec(), in_ch, objs.clone(), s, e, dur),
        "mix_ramp_segment",
    );
    assert_same_value(
        old::mix_ramp_prepared(pcm, in_ch, &objs, s, e, dur),
        new::mix_ramp_prepared(pcm, in_ch, &objs, s, e, dur),
        "mix_ramp_prepared",
    );
}

fn jrender(pcm: &[i64], in_ch: i64, total: i64, segs: Value) {
    assert_same_value(
        old::render_all(pcm, in_ch, total, &segs),
        new::render_all(pcm, in_ch, total, &segs),
        "render_all",
    );
}

#[test]
fn json_static_parity_10_cases() {
    jstatic(
        &[100, 200, 300, 400],
        2,
        json!([[0, 0, 1.0], [1, 1, 1.0]]),
        0,
        2,
    );
    jstatic(&[100], 1, json!([[999, 0, 1.0]]), 5, 5); // 空段越界不触碰
    jstatic(&[100], 1, json!([[0, 0, 1.0]]), 3, 1); // start>end
    jstatic(&[100], 1, json!([[0, 0, 0.0]]), 0, 1); // 零增益
    jstatic(&[-100], 1, json!([[0, 0, 1.0]]), 0, 1); // 负样本
    jstatic(&[100], 1, json!([[0, 12, 1.0]]), 0, 1); // k>=12 忽略
    jstatic(&[1], 1, json!([[0, 0, 0.5]]), 0, 1); // 半偶舍入 0.5->0
    jstatic(&[3], 1, json!([[0, 0, 0.5]]), 0, 1); // 1.5->2
    jstatic(&[40000], 1, json!([[0, 0, 1.0]]), 0, 1); // 上裁剪
    jstatic(&[-40000], 1, json!([[0, 0, 1.0]]), 0, 1); // 下裁剪
}

#[test]
fn json_ramp_parity_8_cases() {
    let gains = Value::Array(vec![json!(1.0); 12]);
    let zeros = Value::Array(vec![json!(0.0); 12]);
    let objs = json!([[0, gains, zeros]]);
    jramp(&[100], 1, objs.clone(), 5, 5, 0); // ramp_dur=0 先报错
    jramp(&[1000, 1000], 1, objs.clone(), 0, 2, 2); // 正常插值
    jramp(&[100, 100], 1, objs.clone(), 0, 2, 2); // 不同输入
    jramp(&[1000, 1000], 1, objs.clone(), 0, 2, 1); // alpha clamp
    jramp(&[0, 0], 1, objs.clone(), 0, 2, 2); // xv=0 跳过
    jramp(&[100], 1, objs.clone(), 5, 5, 2); // 空段短路
    jramp(&[100], 1, json!([[999, [1.0], [0.0]]]), 0, 1, 2); // 输入越界
    jramp(&[1000], 1, json!([[0, [1.0, 2.0], [0.0, 0.0]]]), 0, 1, 3); // 短增益向量
}

#[test]
fn json_render_parity_6_cases() {
    jrender(
        &[100, 200],
        1,
        2,
        json!([
            [0, 1, 0, [[0, 0, 1.0]]],
            [1, 2, 1, [[[0, [1.0], [0.0]]], 2]]
        ]),
    ); // 多段混合
    jrender(
        &[40000, 40000],
        1,
        2,
        json!([[0, 1, 0, [[0, 0, 1.0]]], [1, 2, 0, [[0, 0, 1.0]]]]),
    ); // clip_count 累计
    jrender(&[100], 1, 1, json!([[5, 5, 0, [[999, 0, 1.0]]]])); // 段内 start>=end
    jrender(&[100], 1, 1, json!([[0, 1, 0, [[999, 0, 1.0]]]])); // 段错误传播
    jrender(&[100], 1, 1, json!([])); // 空段表
    jrender(&[100], 1, 1, json!([[0, 1, 9, []]])); // 未知 kind 走 ramp 分支
}
