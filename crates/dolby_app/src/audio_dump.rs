//! `AudioDump.java` 纯逻辑完整迁移：dumpsys 解析、播放特征/主路挑选、ac4/hrircfg 应答、
//! codec 归属、拆轨器归属与蓝牙耳机编码。
//!
//! 与 Java 对齐的关键细节：
//! - `text.trim()` 只裁 `<= U+0020`（复用 `java_trim`）；正则 `\s` / `\S` / `\d` / `\w` 均为 ASCII 定义。
//! - `String.split("\n")`（limit=0）去掉末尾空行，但空串本身返回 `[""]`。
//! - `text.trim().split("\\s+")` 在空串上返回 `[""]`。
//! - 零外部依赖：不引入 `regex` crate，所有模式匹配按 Java `Pattern` 语义手写。

use std::collections::BTreeMap;

use crate::ac4_probe::Ac4Probe;
use crate::audio_names;
use crate::audio_text::Source;
use crate::java_math::java_trim;
use crate::playing::Playing;

// ---------------------------------------------------------------------------
// 基础 Java 字符 / 字符串语义
// ---------------------------------------------------------------------------

/// Java 正则默认 `\s`：仅 ASCII 空白 `[ \t\n\x0B\f\r]`。
fn is_re_ws(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\u{000B}' | '\u{000C}' | '\r')
}

/// Java `Character.isWhitespace`（JDK 17，排除 NBSP U+00A0 / U+2007 / U+202F）。
fn java_is_whitespace(c: char) -> bool {
    matches!(c,
        '\u{0009}'..='\u{000D}' | '\u{001C}'..='\u{001F}' | '\u{0020}' | '\u{1680}'
        | '\u{2000}'..='\u{2006}' | '\u{2008}'..='\u{200A}' | '\u{2028}' | '\u{2029}'
        | '\u{205F}' | '\u{3000}')
}

/// BMP `Character.isDigit`（十进制数字 Nd），供 `Character::isDigit` 与 `Integer.parseInt` 使用。
fn java_char_digit(c: char) -> Option<i32> {
    const STARTS: &[u32] = &[
        0x0030, 0x0660, 0x06F0, 0x07C0, 0x0966, 0x09E6, 0x0A66, 0x0AE6, 0x0B66, 0x0BE6, 0x0C66,
        0x0CE6, 0x0D66, 0x0DE6, 0x0E50, 0x0ED0, 0x0F20, 0x1040, 0x1090, 0x17E0, 0x1810, 0x1946,
        0x19D0, 0x1A80, 0x1A90, 0x1B50, 0x1BB0, 0x1C40, 0x1C50, 0xA620, 0xA8D0, 0xA900, 0xA9D0,
        0xA9F0, 0xAA50, 0xABF0, 0xFF10,
    ];
    let code = c as u32;
    if code > 0xFFFF {
        return None;
    }
    for &s in STARTS {
        if code >= s && code < s + 10 {
            return Some((code - s) as i32);
        }
    }
    None
}

/// Java `Integer.parseInt(String)`（十进制，允许首尾 `+`/`-`，拒绝空白与非数字，溢出返回 None）。
fn java_parse_int(s: &str) -> Option<i32> {
    let mut chars = s.chars();
    let first = chars.next()?;
    let (neg, rest): (bool, Vec<char>) = match first {
        '-' => (true, chars.collect()),
        '+' => (false, chars.collect()),
        _ => (false, s.chars().collect()),
    };
    if rest.is_empty() {
        return None;
    }
    let mut mag: i64 = 0;
    for c in rest {
        let d = java_char_digit(c)? as i64;
        mag = mag * 10 + d;
        if mag > 2_147_483_648 {
            return None;
        }
    }
    if !neg && mag > 2_147_483_647 {
        return None;
    }
    Some(if neg { (-mag) as i32 } else { mag as i32 })
}

/// Java `String.split("\n")`（limit=0）：去掉末尾空串；`""` 返回 `[""]`。
fn java_split_lf(s: &str) -> Vec<&str> {
    if s.is_empty() {
        return vec![""];
    }
    let mut v: Vec<&str> = s.split('\n').collect();
    while v.last().is_some_and(|x| x.is_empty()) {
        v.pop();
    }
    v
}

/// Java `text.trim().split("\\s+")`（`trim` 为 `<= U+0020`，`\s+` 为 ASCII 空白）。
fn split_ws(text: &str) -> Vec<String> {
    let t = java_trim(text);
    if t.is_empty() {
        return vec![String::new()];
    }
    t.split(is_re_ws)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// AudioDump `number(String s, int from)`：从 UTF-16 下标 from 起累积数字，int 溢出回绕。
fn number(s: &str, from: usize) -> i32 {
    let mut v: i32 = 0;
    for u in s.encode_utf16().skip(from) {
        let Some(ch) = char::from_u32(u as u32) else {
            break;
        };
        if java_char_digit(ch).is_none() {
            break;
        }
        v = v.wrapping_mul(10).wrapping_add(u as i32 - 48);
    }
    v
}

/// AudioDump `hex(String s)`：第一个匹配 `0x([0-9a-fA-F]+)` 的十六进制值。
fn hex_val(s: &str) -> i64 {
    for (idx, _) in s.match_indices("0x") {
        let tail = &s[idx + 2..];
        let end = tail
            .find(|c: char| !c.is_ascii_hexdigit())
            .unwrap_or(tail.len());
        if end > 0 {
            return u64::from_str_radix(&tail[..end], 16)
                .map(|v| v as i64)
                .unwrap_or(0);
        }
    }
    0
}

// ---------------------------------------------------------------------------
// AudioDump.Playing 解析（parse / finish）
// ---------------------------------------------------------------------------

struct TrackCaps {
    id: i32,
    is_yes: bool,
    pid: i32,
    uid: i32,
    session: i32,
    port: i32,
    format: i32,
    mask: i64,
    rate: i32,
    usage: i32,
    last: String,
}

fn ws1(c: &[char], p: usize) -> Option<usize> {
    let mut i = p;
    while i < c.len() && is_re_ws(c[i]) {
        i += 1;
    }
    if i > p { Some(i) } else { None }
}

fn ws0(c: &[char], mut p: usize) -> usize {
    while p < c.len() && is_re_ws(c[p]) {
        p += 1;
    }
    p
}

fn lit(c: &[char], p: usize, s: &str) -> Option<usize> {
    let mut i = p;
    for ch in s.chars() {
        if i >= c.len() || c[i] != ch {
            return None;
        }
        i += 1;
    }
    Some(i)
}

fn digits(c: &[char], p: usize) -> Option<(usize, String)> {
    let mut i = p;
    while i < c.len() && c[i].is_ascii_digit() {
        i += 1;
    }
    if i == p {
        return None;
    }
    Some((i, c[p..i].iter().collect()))
}

fn hex8(c: &[char], p: usize) -> Option<(usize, String)> {
    if p + 8 > c.len() {
        return None;
    }
    for &ch in &c[p..p + 8] {
        if !ch.is_ascii_hexdigit() {
            return None;
        }
    }
    Some((p + 8, c[p..p + 8].iter().collect()))
}

fn nonspace1(c: &[char], p: usize) -> Option<(usize, String)> {
    let mut i = p;
    while i < c.len() && !is_re_ws(c[i]) {
        i += 1;
    }
    if i == p {
        return None;
    }
    Some((i, c[p..i].iter().collect()))
}

/// TRACK 模式中除去可选 `(?:\S{1,2}\s+)?` 之后的主体部分。
fn track_body(c: &[char], start: usize) -> Option<TrackCaps> {
    let (p, g1) = digits(c, start)?;
    let p = ws1(c, p)?;
    let (p, g2) = if let Some(p2) = lit(c, p, "yes") {
        (p2, "yes")
    } else if let Some(p2) = lit(c, p, "no") {
        (p2, "no")
    } else {
        return None;
    };
    let p = ws1(c, p)?;
    let (p, g3) = digits(c, p)?;
    let p = lit(c, p, "/")?;
    let p = ws0(c, p);
    let (p, g4) = digits(c, p)?;
    let p = ws1(c, p)?;
    let (p, g5) = digits(c, p)?;
    let p = ws1(c, p)?;
    let (p, g6) = digits(c, p)?;
    let p = ws1(c, p)?;
    let (p, _g7) = nonspace1(c, p)?;
    let p = ws1(c, p)?;
    let p = lit(c, p, "0x")?;
    // g8: ([0-9a-fA-F]+)，后面紧跟空白
    let mut pe = p;
    while pe < c.len() && c[pe].is_ascii_hexdigit() {
        pe += 1;
    }
    if pe == p {
        return None;
    }
    let p = ws1(c, pe)?;
    let (p, g9) = hex8(c, p)?;
    let p = ws1(c, p)?;
    let (p, g10) = hex8(c, p)?;
    let p = ws1(c, p)?;
    let (p, g11) = digits(c, p)?;
    let p = ws1(c, p)?;
    let (p, _g12) = digits(c, p)?;
    let p = ws1(c, p)?;
    let (p, g13) = digits(c, p)?;
    let p = ws1(c, p)?;
    let (p, _g14) = digits(c, p)?;
    let p = ws1(c, p)?;
    let (_pend, g15) = nonspace1(c, p)?;

    Some(TrackCaps {
        id: g1.parse().unwrap_or(0),
        is_yes: g2 == "yes",
        pid: g3.parse().unwrap_or(0),
        uid: g4.parse().unwrap_or(0),
        session: g5.parse().unwrap_or(0),
        port: g6.parse().unwrap_or(0),
        format: u32::from_str_radix(&g9, 16).unwrap_or(0) as i32,
        mask: i64::from_str_radix(&g10, 16).unwrap_or(0),
        rate: g11.parse().unwrap_or(0),
        usage: g13.parse().unwrap_or(0),
        last: g15,
    })
}

/// Java `TRACK` 正则 `find()`（含 `^` 行首锚点）。
fn match_track(line: &str) -> Option<TrackCaps> {
    let c: Vec<char> = line.chars().collect();
    let p0 = ws1(&c, 0)?;
    // 贪婪可选 `(?:\S{1,2}\s+)?`：先尝试带前缀（长度 2 再 1，且 UTF-16 长度 <=2），再尝试不带。
    for k in [2usize, 1usize] {
        if p0 + k <= c.len() {
            let slice = &c[p0..p0 + k];
            let utf16_len: usize = slice.iter().map(|ch| ch.len_utf16()).sum();
            if utf16_len <= 2 && slice.iter().all(|ch| !is_re_ws(*ch)) {
                if let Some(after) = ws1(&c, p0 + k) {
                    if let Some(cap) = track_body(&c, after) {
                        return Some(cap);
                    }
                }
            }
        }
    }
    track_body(&c, p0)
}

/// Java `THREAD` 正则：`^\S[^\n]*thread 0x[0-9a-f]+, name ([^,]+), tid \d+, type (\d+) \((\w+)\)`。
/// `[^\n]*` 贪婪 → 若一行有多个候选，取最靠右的合法匹配。
fn match_thread_type(line: &str) -> Option<i32> {
    let first = line.chars().next()?;
    if is_re_ws(first) {
        return None;
    }
    let min_pos = first.len_utf8();
    let candidates: Vec<usize> = line
        .match_indices("thread 0x")
        .map(|(i, _)| i)
        .filter(|&i| i >= min_pos)
        .collect();
    for pos in candidates.into_iter().rev() {
        let mut rest = &line[pos + "thread 0x".len()..];
        let hlen = rest
            .find(|ch: char| !(ch.is_ascii_digit() || ('a'..='f').contains(&ch)))
            .unwrap_or(rest.len());
        if hlen == 0 {
            continue;
        }
        rest = &rest[hlen..];
        let Some(after_name_kw) = rest.strip_prefix(", name ") else {
            continue;
        };
        // [^,]+ 到第一个逗号为止
        let comma = after_name_kw.find(',').unwrap_or(after_name_kw.len());
        if comma == 0 {
            continue;
        }
        let Some(after_tid_kw) = after_name_kw[comma..].strip_prefix(", tid ") else {
            continue;
        };
        let d1 = after_tid_kw
            .find(|ch: char| !ch.is_ascii_digit())
            .unwrap_or(after_tid_kw.len());
        if d1 == 0 {
            continue;
        }
        let Some(after_type_kw) = after_tid_kw[d1..].strip_prefix(", type ") else {
            continue;
        };
        let d2 = after_type_kw
            .find(|ch: char| !ch.is_ascii_digit())
            .unwrap_or(after_type_kw.len());
        if d2 == 0 {
            continue;
        }
        let type_str = &after_type_kw[..d2];
        let Some(after_open) = after_type_kw[d2..].strip_prefix(" (") else {
            continue;
        };
        let wlen = after_open
            .find(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))
            .unwrap_or(after_open.len());
        if wlen == 0 {
            continue;
        }
        if !after_open[wlen..].starts_with(')') {
            continue;
        }
        return type_str.parse::<i32>().ok();
    }
    None
}

fn finish(out: &mut Vec<Playing>, here: &mut Vec<Playing>, th: &Option<Playing>, dap: bool) {
    if let Some(th) = th {
        if th.thread_type != 3 && th.thread_type != 6 {
            for p in here.iter_mut() {
                p.thread_type = th.thread_type;
                p.thread_rate = th.thread_rate;
                p.hal_format = th.hal_format;
                p.hal_mask = th.hal_mask;
                p.devices = th.devices;
                p.dap = dap;
                out.push(p.clone());
            }
        }
    }
    here.clear();
}

/// Java `AudioDump.parse(String dump)`：解析 dumpsys media.audio_policy / audioflinger 输出中的播放轨。
pub fn parse(dump: &str) -> Vec<Playing> {
    let mut out: Vec<Playing> = Vec::new();
    let mut cur: Option<Playing> = None;
    let mut here: Vec<Playing> = Vec::new();
    let mut log = false;
    let mut dap = false;

    for line in java_split_lf(dump) {
        if let Some(tt) = match_thread_type(line) {
            finish(&mut out, &mut here, &cur, dap);
            cur = Some(Playing {
                thread_type: tt,
                ..Default::default()
            });
            log = false;
            dap = false;
            continue;
        }
        if cur.is_none() {
            continue;
        }
        let first = line.chars().next();
        if let Some(f) = first {
            if !java_is_whitespace(f) && line.contains(" thread 0x") {
                finish(&mut out, &mut here, &cur, dap);
                cur = None;
                continue;
            }
        }
        let s = java_trim(line);
        if s.starts_with("Local log") {
            log = true;
        }
        if cur.is_some() {
            let c = cur.as_mut().unwrap();
            if s.starts_with("Sample rate: ") {
                c.thread_rate = number(s, 13);
            } else if s.starts_with("HAL format: ") {
                c.hal_format = hex_val(s) as i32;
            } else if s.starts_with("Channel mask: ") {
                c.hal_mask = hex_val(s);
            } else if s.starts_with("Output devices: ") {
                c.devices = hex_val(s);
            } else if s == "- name: DAP" {
                dap = true;
            } else if !log && (s.contains(" yes ") || s.starts_with("yes ")) {
                if let Some(m) = match_track(line) {
                    if m.is_yes {
                        here.push(Playing {
                            id: m.id,
                            pid: m.pid,
                            uid: m.uid,
                            session: m.session,
                            port: m.port,
                            format: m.format,
                            mask: m.mask,
                            rate: m.rate,
                            usage: m.usage,
                            muted: m.last == "-inf",
                            ..Default::default()
                        });
                    }
                }
            }
        }
    }
    finish(&mut out, &mut here, &cur, dap);
    out
}

/// Java `AudioDump.key(Playing p)`：10 个稳定特征字段以 `/` 连接。
pub fn key(p: &Playing) -> String {
    format!(
        "{}/{}/{}/{}/{}/{}/{}/{}/{}/{}",
        p.pid, p.uid, p.session, p.id, p.port, p.format, p.mask, p.rate, p.thread_type, p.devices
    )
}

/// Java `AudioDump.main(List<Playing> list)`：打分最高且严格更高才替换（同分取先出现者）。
pub fn main(list: &[Playing]) -> Option<&Playing> {
    let mut best: Option<&Playing> = None;
    let mut score = -1;
    for p in list {
        let mut s = 0;
        if p.usage == 1 {
            s += 8;
        } else if p.usage == 14 {
            s += 4;
        } else if p.usage == 0 {
            s += 2;
        } else if p.usage != 16 {
            continue;
        }
        if !p.muted {
            s += 16;
        }
        if p.thread_type == 7 {
            s += 2;
        }
        if Playing::channels(p.mask) > 2 {
            s += 2;
        }
        if p.thread_type == 1 || p.thread_type == 4 || p.thread_type == 8 {
            s += 1;
        }
        if s > score {
            score = s;
            best = Some(p);
        }
    }
    best
}

/// Java `AudioDump.channels(long mask)`（与 `Playing::channels` 一致）。
pub fn channels(mask: i64) -> i32 {
    Playing::channels(mask)
}

// ---------------------------------------------------------------------------
// 播放器归属 / ac4 & cfg 应答
// ---------------------------------------------------------------------------

/// Java `AudioDump.playerExclusive(String text, int pid)`。
pub fn player_exclusive(text: Option<&str>, pid: i32) -> bool {
    let Some(text) = text else {
        return false;
    };
    if pid <= 0 {
        return false;
    }
    let mut seen = false;
    for raw in java_split_lf(text) {
        let l = java_trim(raw);
        if l.is_empty() {
            continue;
        }
        if !l.chars().all(|c| java_char_digit(c).is_some()) || l.encode_utf16().count() >= 10 {
            return false;
        }
        if java_parse_int(l) != Some(pid) {
            return false;
        }
        seen = true;
    }
    seen
}

/// 辅助程序 `ac4` 命令的回答是不是"日志有记录、却没有一个在解码"。
pub fn ac4_idle(text: Option<&str>) -> bool {
    let Some(text) = text else {
        return false;
    };
    let w = split_ws(text);
    w.len() >= 3 && w[0] == "ac4" && w[1] == "0" && w[2] == "1"
}

/// Java `AudioDump.ac4SoleNoObjects(String text)`："ac4 1 x 1" 四字段或七字段。
pub fn ac4_sole_no_objects(text: Option<&str>) -> bool {
    let Some(text) = text else {
        return false;
    };
    let w = split_ws(text);
    (w.len() == 4 || w.len() == 7) && w[0] == "ac4" && w[1] == "1" && w[3] == "1"
}

/// Java `AudioDump.ac4DecoderKind(String text)`：返回 "AC4 IMS" / "AC4 A-JOC" / "AC4" 或 None。
pub fn ac4_decoder_kind(text: Option<&str>) -> Option<&'static str> {
    let text = text?;
    let w = split_ws(text);
    if w.len() != 7 || w[0] != "ac4" || w[1] != "1" {
        return None;
    }
    let ims = java_parse_int(&w[4])?;
    let obj = java_parse_int(&w[5])?;
    let chan = java_parse_int(&w[6])?;
    if ims < 0 || obj < 0 || chan < 0 || ims.wrapping_add(obj).wrapping_add(chan) != 1 {
        return None;
    }
    Some(if ims == 1 {
        "AC4 IMS"
    } else if obj == 1 {
        "AC4 A-JOC"
    } else {
        "AC4"
    })
}

/// Java `AudioDump.parseAc4Cfg(String text)`："ac4cfg <ims 0|1> <tune 0..3> <mc 0|1>"。
pub fn parse_ac4_cfg(text: Option<&str>) -> Option<[i32; 3]> {
    let text = text?;
    let w = split_ws(text);
    if w.len() < 4 || w[0] != "ac4cfg" {
        return None;
    }
    let ims = java_parse_int(&w[1])?;
    let tune = java_parse_int(&w[2])?;
    let mc = java_parse_int(&w[3])?;
    if (ims != 0 && ims != 1) || !(0..=3).contains(&tune) || (mc != 0 && mc != 1) {
        return None;
    }
    Some([ims, tune, mc])
}

/// Java `AudioDump.parseHrirCfg(String text)`："hrircfg <0..3> <0..3>"。
pub fn parse_hrir_cfg(text: Option<&str>) -> Option<[i32; 2]> {
    let text = text?;
    let w = split_ws(text);
    if w.len() < 3 || w[0] != "hrircfg" {
        return None;
    }
    let want = java_parse_int(&w[1])?;
    let now = java_parse_int(&w[2])?;
    if !(0..=3).contains(&want) || !(0..=3).contains(&now) {
        return None;
    }
    Some([want, now])
}

/// 把只是备着、没在解码的 AC4 解码器从名单里去掉。
pub fn drop_idle_ac4(names: Vec<String>, ac4_answer: Option<&str>) -> Vec<String> {
    if !ac4_idle(ac4_answer) {
        return names;
    }
    names
        .into_iter()
        .filter(|n| !Ac4Probe::probed_codec(n))
        .collect()
}

// ---------------------------------------------------------------------------
// codecClients / codecs
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CodecClients {
    pub names: Vec<String>,
    pub signature: String,
    pub foreign_vendor_ac4: i32,
}

/// 匹配 `^\s*<label>\s*(\d+)` 或 `(-?\d+)` 形态的标签行，返回捕获的数字串。
fn match_label_digits(line: &str, label: &str, allow_minus: bool) -> Option<String> {
    let mut rest = line.trim_start_matches(is_re_ws);
    rest = rest.strip_prefix(label)?;
    rest = rest.trim_start_matches(is_re_ws);
    if allow_minus {
        if let Some(r) = rest.strip_prefix('-') {
            let end = r.find(|c: char| !c.is_ascii_digit()).unwrap_or(r.len());
            if end == 0 {
                return None;
            }
            return Some(format!("-{}", &r[..end]));
        }
    }
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    if end == 0 {
        return None;
    }
    Some(rest[..end].to_string())
}

/// Java `RM_NAME = ^\s*Name:\s*(\S+)`。
fn match_name_line(line: &str) -> Option<String> {
    let mut rest = line.trim_start_matches(is_re_ws);
    rest = rest.strip_prefix("Name:")?;
    rest = rest.trim_start_matches(is_re_ws);
    let end = rest.find(is_re_ws).unwrap_or(rest.len());
    if end == 0 {
        return None;
    }
    Some(rest[..end].to_string())
}

/// Java `String.compareTo`（UTF-16 code unit 字典序）。
fn java_str_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// Java `AudioDump.codecClients(String dump, int pid)`。
pub fn codec_clients(dump: &str, pid: i32) -> CodecClients {
    let mut out = CodecClients::default();
    let mut pairs: Vec<String> = Vec::new();
    let mut cur: i32 = -1;
    let mut seq: i32 = 0;
    let mut cur_id: i64 = i64::MIN;

    for line in java_split_lf(dump) {
        if line.contains("Events logs") {
            break;
        }
        if let Some(s) = match_label_digits(line, "Pid:", false) {
            cur = s.parse::<i32>().unwrap_or(0);
            cur_id = i64::MIN;
            continue;
        }
        if let Some(s) = match_label_digits(line, "Id:", true) {
            cur_id = s.parse::<i64>().unwrap_or(i64::MIN);
            continue;
        }
        if let Some(n) = match_name_line(line) {
            if cur != pid {
                if Ac4Probe::probed_codec(&n) {
                    out.foreign_vendor_ac4 += 1;
                }
                continue;
            }
            if audio_names::codec_kind(Some(&n)).is_none() || n.contains("encoder") {
                continue;
            }
            out.names.push(n.clone());
            let id = if cur_id != i64::MIN {
                cur_id
            } else {
                seq = seq.wrapping_sub(1);
                seq as i64
            };
            pairs.push(format!("{}:{}", id, n));
            cur_id = i64::MIN;
        }
    }
    pairs.sort_by(|a, b| java_str_cmp(a, b));
    out.signature = pairs.join("|");
    out
}

/// Java `AudioDump.codecs(String dump, int pid)`。
pub fn codecs(dump: &str, pid: i32) -> Vec<String> {
    codec_clients(dump, pid).names
}

// ---------------------------------------------------------------------------
// extractors / uniqueExtractor / systemHasActive
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Extractors {
    pub system: i32,
    pub active: BTreeMap<i32, Vec<Source>>,
}

impl Extractors {
    pub fn new() -> Self {
        Self {
            system: -1,
            active: BTreeMap::new(),
        }
    }
}

/// Java `AudioDump.extractors(String dump)`。
pub fn extractors(dump: &str) -> Extractors {
    let mut out = Extractors::new();
    let mut owner: i32 = -1;
    let mut owner_active = false;
    let mut owner_class = String::new();

    for line in java_split_lf(dump) {
        if line.starts_with("mediaserver ") {
            out.system = number(line, 12);
            continue;
        }
        if let Some((own, act)) = ex_pid_match(line) {
            owner = own;
            owner_active = act;
            owner_class = ex_owner_match(line).unwrap_or_default();
            continue;
        }
        if !owner_active || !line.contains("track {") || !java_trim(line).ends_with(": active") {
            continue;
        }
        let Some(mime) = ex_mime_match(line) else {
            continue;
        };
        if !mime.starts_with("audio/") {
            continue;
        }
        let mut s = Source {
            kind: audio_names::mime_kind(Some(&mime)),
            ..Default::default()
        };
        if mime == "audio/raw" && owner_class == "FLAC" {
            s.kind = Some("FLAC".to_string());
        }
        for (key, val) in ex_int_matches(line) {
            let v: i32 = val.parse().unwrap_or(0);
            match key.as_str() {
                "#chn" => s.channels = v,
                "srte" => s.rate = v,
                "brte" => s.bitrate = v as i64,
                _ => s.bits = v,
            }
        }
        out.active.entry(owner).or_default().push(s);
    }
    out
}

/// Java `EX_PID = , pid (\d+): (active|deleted)\s*$`（返回属主 pid 与是否 active）。
fn ex_pid_match(line: &str) -> Option<(i32, bool)> {
    for (idx, _) in line.match_indices(", pid ") {
        let rest = &line[idx + 6..];
        let dlen = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        if dlen == 0 {
            continue;
        }
        let after_num = &rest[dlen..];
        for (kw, active) in [(": active", true), (": deleted", false)] {
            if let Some(tail) = after_num.strip_prefix(kw) {
                if tail.chars().all(is_re_ws) {
                    return rest[..dlen].parse::<i32>().ok().map(|v| (v, active));
                }
            }
        }
    }
    None
}

/// Java `EX_OWNER = (\w+)Extractor for mime`。
fn ex_owner_match(line: &str) -> Option<String> {
    for (idx, _) in line.match_indices("Extractor for mime") {
        let before = &line[..idx];
        let start = before
            .char_indices()
            .rev()
            .take_while(|(_, ch)| ch.is_ascii_alphanumeric() || *ch == '_')
            .last()
            .map(|(i, _)| i);
        if let Some(s) = start {
            let word = &before[s..];
            if !word.is_empty() {
                return Some(word.to_string());
            }
        }
    }
    None
}

/// Java `EX_MIME = mime: \(char\*\) ([\w/.+-]+)`。
fn ex_mime_match(line: &str) -> Option<String> {
    let is_mc = |ch: char| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '/' | '.' | '+' | '-');
    for (idx, _) in line.match_indices("mime: (char*) ") {
        let tail = &line[idx + "mime: (char*) ".len()..];
        let end = tail.find(|ch: char| !is_mc(ch)).unwrap_or(tail.len());
        if end > 0 {
            return Some(tail[..end].to_string());
        }
    }
    None
}

/// Java `EX_INT = (#chn|srte|brte|bits): \(int32_t\) (\d+)` 的非重叠多次 find。
fn ex_int_matches(line: &str) -> Vec<(String, String)> {
    let prefixes: [(&str, &str); 4] = [
        ("#chn", "#chn: (int32_t) "),
        ("srte", "srte: (int32_t) "),
        ("brte", "brte: (int32_t) "),
        ("bits", "bits: (int32_t) "),
    ];
    let mut res = Vec::new();
    let mut pos = 0;
    while pos < line.len() {
        let mut matched = false;
        for (key, pat) in prefixes {
            if line[pos..].starts_with(pat) {
                let digits_start = pos + pat.len();
                let tail = &line[digits_start..];
                let dlen = tail
                    .find(|c: char| !c.is_ascii_digit())
                    .unwrap_or(tail.len());
                if dlen > 0 {
                    res.push((key.to_string(), tail[..dlen].to_string()));
                    pos = digits_start + dlen;
                    matched = true;
                    break;
                }
            }
        }
        if !matched {
            // 前进到下一个 char 边界
            let ch_len = line[pos..]
                .chars()
                .next()
                .map(|c| c.len_utf8())
                .unwrap_or(1);
            pos += ch_len;
        }
    }
    res
}

/// Java `AudioDump.uniqueExtractor(Extractors ex, int owner)`。
pub fn unique_extractor(ex: &Extractors, owner: i32) -> Option<Source> {
    ex.active.get(&owner).and_then(|l| {
        if l.len() == 1 {
            Some(l[0].clone())
        } else {
            None
        }
    })
}

/// Java `AudioDump.systemHasActive(Extractors ex)`。
pub fn system_has_active(ex: &Extractors) -> bool {
    ex.active.get(&ex.system).is_some_and(|l| !l.is_empty())
}

// ---------------------------------------------------------------------------
// bluetooth(String dump)
// ---------------------------------------------------------------------------

/// 匹配 `mSampleRate:0x[0-9a-f]+\((\d+)\)` 或 `mBitsPerSample:...`，返回括号内十进制串。
fn match_hex_paren_part(part: &str, literal: &str) -> Option<String> {
    for (idx, _) in part.match_indices(literal) {
        let after = &part[idx + literal.len()..];
        let hlen = after
            .find(|c: char| !(c.is_ascii_digit() || ('a'..='f').contains(&c)))
            .unwrap_or(after.len());
        if hlen == 0 {
            continue;
        }
        let Some(rest) = after[hlen..].strip_prefix('(') else {
            continue;
        };
        let dlen = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        if dlen == 0 || !rest[dlen..].starts_with(')') {
            continue;
        }
        return Some(rest[..dlen].to_string());
    }
    None
}

/// Java `AudioDump.bluetooth(String dump)`：当前蓝牙耳机实际用的编码，拿不到返回 None。
pub fn bluetooth(dump: &str) -> Option<String> {
    for line in java_split_lf(dump) {
        let Some(i) = line.find("mCodecConfig:") else {
            continue;
        };
        let mut part = &line[i..];
        if let Some(e) = part.find('}') {
            if e > 0 {
                part = &part[..e];
            }
        }
        // BT = codecName:\s*([^,}]+)
        let mut found_name: Option<String> = None;
        for (idx, _) in part.match_indices("codecName:") {
            let after = part[idx + "codecName:".len()..].trim_start_matches(is_re_ws);
            let end = after
                .find(|c: char| c == ',' || c == '}')
                .unwrap_or(after.len());
            if end > 0 {
                found_name = Some(after[..end].to_string());
                break;
            }
        }
        let Some(raw_name) = found_name else {
            continue;
        };
        let name = java_trim(&raw_name);
        if name == "INVALID CODEC" {
            continue;
        }
        let mut b = name.to_string();
        let bits = match match_hex_paren_part(part, "mBitsPerSample:0x") {
            Some(d) => Some(format!("{}bit", d)),
            None => None,
        };
        let rate = match match_hex_paren_part(part, "mSampleRate:0x") {
            Some(d) => java_parse_int(&d).and_then(audio_names::rate),
            None => None,
        };
        if bits.is_some() || rate.is_some() {
            let mid = match (&bits, &rate) {
                (Some(bt), None) => bt.clone(),
                (None, Some(r)) => r.clone(),
                (Some(bt), Some(r)) => format!("{}/{}", bt, r),
                (None, None) => unreachable!(),
            };
            b.push(' ');
            b.push_str(&mid);
        }
        return Some(b);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ac4_idle_distinguishes_idle_from_busy_or_malformed() {
        assert!(ac4_idle(Some("ac4 0 1")));
        assert!(ac4_idle(Some("  ac4 0 1  ")));
        assert!(!ac4_idle(Some("ac4 1 1")));
        assert!(!ac4_idle(Some("ac4 0 0")));
        assert!(!ac4_idle(Some("")));
        assert!(!ac4_idle(None));
    }

    #[test]
    fn drop_idle_ac4_removes_vendor_when_idle_only() {
        let names = vec![
            "c2.dolby.ac4.decoder".to_string(),
            "x".to_string(),
            "OMX.dolby.ac4.decoder.secure".to_string(),
        ];
        let out = drop_idle_ac4(names.clone(), Some("ac4 0 1"));
        assert_eq!(out, vec!["x".to_string()]);
    }

    #[test]
    fn drop_idle_ac4_keeps_list_when_not_idle() {
        let names = vec!["c2.dolby.ac4.decoder".to_string(), "x".to_string()];
        assert_eq!(drop_idle_ac4(names.clone(), Some("ac4 1 1")), names);
        assert_eq!(drop_idle_ac4(names.clone(), None), names);
        assert_eq!(drop_idle_ac4(names.clone(), Some("")), names);
    }

    #[test]
    fn split_java_lf_and_ws_match_java_split() {
        assert_eq!(java_split_lf(""), vec![""]);
        assert!(java_split_lf("\n").is_empty());
        assert_eq!(java_split_lf("a\n\n"), vec!["a"]);
        assert_eq!(java_split_lf("a\r\nb"), vec!["a\r", "b"]);
        assert_eq!(
            split_ws("\u{00A0}ac4\u{00A0}0\u{00A0}1\u{00A0}"),
            vec!["\u{00A0}ac4\u{00A0}0\u{00A0}1\u{00A0}"]
        );
        assert!(!ac4_idle(Some("\u{00A0}ac4 0 1\u{00A0}")));
    }
}
