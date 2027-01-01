//! `PlaybackFormat.java` 纯逻辑迁移：合成一路声音的格式结论。
//! Java 的 LinkedHashMap/LinkedHashSet 在 Rust 用 Vec<(K, Vec<String>)>/Vec<String> +
//! 手动保序去重替代（零新依赖，插入顺序与更新不换位语义一致）。

use crate::audio_names;
use crate::audio_text::Source;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaybackFormat {
    pub kind: Option<String>,
    pub decoder: Option<String>,
    pub source: Option<Source>,
    pub inferred: bool,
}

impl PlaybackFormat {
    pub fn new(
        kind: Option<&str>,
        decoder: Option<String>,
        source: Option<Source>,
        inferred: bool,
    ) -> Self {
        Self {
            kind: kind.map(str::to_string),
            decoder,
            source,
            inferred,
        }
    }

    pub fn as_inferred_ims(f: &PlaybackFormat) -> Self {
        Self::new(Some("AC4 IMS"), f.decoder.clone(), f.source.clone(), true)
    }

    pub fn by_decoder(f: &PlaybackFormat, kind: &str) -> Self {
        let s = f
            .source
            .clone()
            .filter(|s| s.kind.as_deref().map_or(true, |k| k == kind || k == "AC4"));
        Self::new(Some(kind), f.decoder.clone(), s, false)
    }

    pub fn label(&self) -> String {
        self.kind.clone().unwrap_or_else(|| "PCM".to_string())
    }
}

/// 两个格式名是不是兼容的变体。
pub fn compat(a: Option<&str>, b: Option<&str>) -> bool {
    let (Some(a), Some(b)) = (a, b) else {
        return false;
    };
    if a == b {
        return true;
    }
    if a == "AC3 / E-AC3" {
        return b == "AC3" || b.starts_with("E-AC3");
    }
    if b == "AC3 / E-AC3" {
        return a == "AC3" || a.starts_with("E-AC3");
    }
    if a == "AC4" {
        return b.starts_with("AC4 ");
    }
    if b == "AC4" {
        return a.starts_with("AC4 ");
    }
    if a == "E-AC3" {
        return b == "E-AC3 JOC";
    }
    if b == "E-AC3" {
        return a == "E-AC3 JOC";
    }
    if a == "DTS" {
        return b == "DTS-HD";
    }
    if b == "DTS" {
        return a == "DTS-HD";
    }
    false
}

/// 候选格式能不能承载这份提示。
pub fn carries(candidate: &str, hint: Option<&str>) -> bool {
    compat(Some(candidate), hint) || (candidate == "PCM" && hint == Some("FLAC"))
}

/// 通用家族名 + 积极的子类型证据 -> 加细；已经具体的绝不降级。
pub fn refine<'a>(kind: &'a str, src_kind: Option<&'a str>) -> &'a str {
    let Some(s) = src_kind else { return kind };
    if kind == "PCM" && s == "FLAC" {
        return s;
    }
    if kind == "E-AC3" && s == "E-AC3 JOC" {
        return s;
    }
    if kind == "AC4" && (s == "AC4 A-JOC" || s == "AC4 IMS") {
        return s;
    }
    if kind == "DTS" && s == "DTS-HD" {
        return s;
    }
    if kind == "AC3 / E-AC3" && (s == "AC3" || s.starts_with("E-AC3")) {
        return s;
    }
    kind
}

/// 两个兼容的格式名里更具体的那个。
pub fn concrete<'a>(a: &'a str, b: &'a str) -> &'a str {
    if a == b {
        return a;
    }
    if a == "AC3 / E-AC3" {
        return b;
    }
    if b == "AC3 / E-AC3" {
        return a;
    }
    if a == "AC4" || a == "E-AC3" || a == "DTS" {
        return b;
    }
    a
}

/// 合成拆轨（活体）与文件（可能预先打开）两份来源。
pub fn hint(extracted: Option<&Source>, local: Option<&Source>) -> Option<Source> {
    let Some(ex) = extracted.filter(|s| s.kind.is_some()) else {
        return local.cloned();
    };
    let lo = match local.filter(|s| s.kind.is_some()) {
        Some(l) => l,
        None => return Some(ex.clone()),
    };
    let ek = ex.kind.as_deref();
    let lk = lo.kind.as_deref();
    if !compat(ek, lk) {
        return Some(ex.clone());
    }
    if ex.rate > 0 && lo.rate > 0 && ex.rate != lo.rate {
        return Some(ex.clone());
    }
    let mut m = Source::default();
    m.kind = Some(concrete(ek.unwrap(), lk.unwrap()).to_string());
    m.channels = if ex.channels > 0 {
        ex.channels
    } else {
        lo.channels
    };
    m.rate = if ex.rate > 0 { ex.rate } else { lo.rate };
    m.bits = if ex.bits > 0 { ex.bits } else { lo.bits };
    m.bitrate = if ex.bitrate > 0 {
        ex.bitrate
    } else {
        lo.bitrate
    };
    m.average = if ex.bitrate > 0 {
        ex.average
    } else {
        lo.average
    };
    m.objects = if ex.objects > 0 {
        ex.objects
    } else {
        lo.objects
    };
    m.header = ex.header || lo.header;
    Some(m)
}

/// 按 LinkedHashMap 插入顺序保序去重的候选表：key -> 去重后的解码器名列表。
pub type ByKind = Vec<(String, Vec<String>)>;

fn by_kind_from_names(names: Option<&[String]>) -> ByKind {
    let mut by_kind: ByKind = Vec::new();
    let Some(names) = names else { return by_kind };
    for n in names {
        let Some(k) = audio_names::codec_kind(Some(n)) else {
            continue;
        };
        if let Some((_, list)) = by_kind.iter_mut().find(|(key, _)| key == k) {
            if !list.contains(n) {
                list.push(n.clone());
            }
        } else {
            by_kind.push((k.to_string(), vec![n.clone()]));
        }
    }
    by_kind
}

fn push_unique(set: &mut Vec<String>, v: String) {
    if !set.contains(&v) {
        set.push(v);
    }
}

/// 匹配候选集合：匹配上的候选各自加细后收敛到同一个答案才作数。
pub fn match_candidates(
    by_kind: &ByKind,
    hint_kind: Option<&str>,
    src: Option<&Source>,
) -> Option<PlaybackFormat> {
    let mut resolved: Vec<String> = Vec::new();
    let mut decoders: Vec<String> = Vec::new();
    let hint_str = src.and_then(|s| s.kind.as_deref()).or(hint_kind);
    for (k, names) in by_kind {
        if !carries(k, hint_kind) {
            continue;
        }
        push_unique(&mut resolved, refine(k, hint_str).to_string());
        for n in names {
            push_unique(&mut decoders, n.clone());
        }
    }
    if resolved.len() != 1 {
        return None;
    }
    let kind = resolved[0].clone();
    let dec = if decoders.len() == 1 {
        Some(decoders[0].clone())
    } else {
        None
    };
    let kept = src
        .filter(|s| compat(Some(&kind), s.kind.as_deref()))
        .cloned();
    Some(PlaybackFormat::new(Some(&kind), dec, kept, false))
}

/// Java `resolve(int format, List<String> names, Source local, Source extracted)`。
pub fn resolve(
    format: i32,
    names: Option<&[String]>,
    local: Option<Source>,
    extracted: Option<Source>,
) -> PlaybackFormat {
    let native_kind = audio_names::compressed(format);

    // 1. 原生压缩格式
    if let Some(nk) = native_kind {
        if nk != "IEC61937" && nk != "压缩格式" {
            let ex = extracted
                .as_ref()
                .filter(|s| compat(Some(nk), s.kind.as_deref()))
                .cloned();
            let lo = local
                .as_ref()
                .filter(|s| compat(Some(nk), s.kind.as_deref()))
                .cloned();
            let src = hint(ex.as_ref(), lo.as_ref());
            let kind = refine(nk, src.as_ref().and_then(|s| s.kind.as_deref())).to_string();
            let kept = src.filter(|s| compat(Some(&kind), s.kind.as_deref()));
            return PlaybackFormat::new(Some(&kind), None, kept, false);
        }
    }
    // 2. 运输格式
    if let Some(nk) = native_kind {
        let src = hint(extracted.as_ref(), local.as_ref());
        if let Some(s) = src.as_ref().filter(|s| s.kind.is_some()) {
            return PlaybackFormat::new(s.kind.as_deref(), None, Some(s.clone()), false);
        }
        return PlaybackFormat::new(Some(nk), None, None, false);
    }

    // 3. PCM：候选解码器保序去重
    let by_kind = by_kind_from_names(names);

    // 3a. 拆轨证据先匹配候选集合
    if let Some(ex) = extracted.as_ref().filter(|s| s.kind.is_some()) {
        if !by_kind.is_empty() {
            let src = hint(extracted.as_ref(), local.as_ref());
            if let Some(r) = match_candidates(&by_kind, ex.kind.as_deref(), src.as_ref()) {
                return r;
            }
            let src = hint(extracted.as_ref(), local.as_ref());
            let kind = src
                .as_ref()
                .and_then(|s| s.kind.as_deref())
                .map(str::to_string);
            return PlaybackFormat::new(kind.as_deref(), None, src, false);
        }
    }

    // 3b. 文件证据匹配候选集合
    if let Some(lo) = local.as_ref().filter(|s| s.kind.is_some()) {
        if !by_kind.is_empty() {
            if let Some(r) = match_candidates(&by_kind, lo.kind.as_deref(), local.as_ref()) {
                return r;
            }
        }
    }

    // 3c. 候选全是一家
    if by_kind.len() == 1 {
        let (k, l) = &by_kind[0];
        let src = hint(extracted.as_ref(), local.as_ref());
        let hint_kind = src
            .as_ref()
            .filter(|s| carries(k, s.kind.as_deref()))
            .and_then(|s| s.kind.as_deref());
        let kind = refine(k, hint_kind).to_string();
        let dec = if l.len() == 1 {
            Some(l[0].clone())
        } else {
            None
        };
        let kept = src.filter(|s| compat(Some(&kind), s.kind.as_deref()));
        return PlaybackFormat::new(Some(&kind), dec, kept, false);
    }

    // 3d. 几家候选又没有旁证
    if !by_kind.is_empty() {
        return PlaybackFormat::new(None, None, None, false);
    }

    // 4. 没有可归因的解码器
    let src = hint(extracted.as_ref(), local.as_ref());
    if let Some(s) = src.as_ref().filter(|s| s.kind.is_some()) {
        return PlaybackFormat::new(s.kind.as_deref(), None, Some(s.clone()), false);
    }
    PlaybackFormat::new(None, None, None, false)
}

/// Java `resolve(int format, String codec, Source local, Source extracted)`。
pub fn resolve_single(
    format: i32,
    codec: Option<&str>,
    local: Option<Source>,
    extracted: Option<Source>,
) -> PlaybackFormat {
    let names: Vec<String> = codec.into_iter().map(str::to_string).collect();
    resolve(format, Some(&names), local, extracted)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src(kind: &str, rate: i32, bitrate: i64) -> Source {
        Source {
            kind: Some(kind.to_string()),
            rate,
            bitrate,
            ..Source::default()
        }
    }

    #[test]
    fn compat_refine_carries_concrete() {
        assert!(compat(Some("AC4"), Some("AC4 IMS")));
        assert!(!compat(Some("AC4 IMS"), Some("AC4 A-JOC")));
        assert!(compat(Some("AC3 / E-AC3"), Some("E-AC3 JOC")));
        assert!(!compat(Some("AC3"), Some("E-AC3")));
        assert!(carries("PCM", Some("FLAC")));
        assert_eq!(refine("AC4", Some("AC4 A-JOC")), "AC4 A-JOC");
        assert_eq!(refine("AC4 IMS", Some("AC4 A-JOC")), "AC4 IMS");
        assert_eq!(concrete("AC4", "AC4 IMS"), "AC4 IMS");
    }

    #[test]
    fn hint_conflict_and_merge() {
        let ex = src("AC4 IMS", 48000, 768_000);
        let lo = src("AC4 A-JOC", 48000, 768_000);
        let h = hint(Some(&ex), Some(&lo)).unwrap();
        assert_eq!(h.kind.as_deref(), Some("AC4 IMS"));
        assert_eq!(h.bitrate, 768_000);

        let lo2 = src("AC4 IMS", 44100, 500_000);
        let h2 = hint(Some(&ex), Some(&lo2)).unwrap();
        assert_eq!(h2.bitrate, 768_000);
    }

    #[test]
    fn as_inferred_ims_and_by_decoder() {
        let f = PlaybackFormat::new(
            Some("AC4"),
            Some("d1".to_string()),
            Some(src("AC4", 48000, 0)),
            false,
        );
        let i = PlaybackFormat::as_inferred_ims(&f);
        assert_eq!(i.kind.as_deref(), Some("AC4 IMS"));
        assert!(i.inferred);
        assert_eq!(i.decoder.as_deref(), Some("d1"));
        let b = PlaybackFormat::by_decoder(&i, "AC4 A-JOC");
        assert_eq!(b.kind.as_deref(), Some("AC4 A-JOC"));
        assert!(!b.inferred);
        // i.source.kind == "AC4"，与 by_decoder 的 "AC4 A-JOC" 兼容 → 保留
        assert!(b.source.is_some());
    }

    #[test]
    fn resolve_native_and_pcm_candidates() {
        let r = resolve_single(0x2200_0000, None, Some(src("AC4 A-JOC", 48000, 0)), None);
        assert_eq!(r.kind.as_deref(), Some("AC4 A-JOC"));
        assert_eq!(r.label(), "AC4 A-JOC");
        let names = vec![
            "c2.dolby.ac4.decoder".to_string(),
            "c2.dolby.ac4.decoder".to_string(),
            "omx.google.flac.decoder".to_string(),
        ];
        let r2 = resolve(0, Some(&names), None, None);
        assert!(r2.kind.is_none());
        assert!(r2.decoder.is_none());
        let r3 = resolve(0, Some(&names[..1]), Some(src("FLAC", 48000, 0)), None);
        // 单一 AC4 候选，FLAC 旁证与 AC4 不兼容 → 仍判 AC4 且丢弃 source
        assert_eq!(r3.kind.as_deref(), Some("AC4"));
        assert!(r3.source.is_none());
    }

    #[test]
    fn by_kind_preserves_insertion_order() {
        let names = vec![
            "c2.dolby.ac4.decoder".to_string(),
            "omx.google.flac.decoder".to_string(),
            "c2.dolby.ac4.decoder.secure".to_string(),
        ];
        let bk = by_kind_from_names(Some(&names));
        assert_eq!(bk.len(), 2);
        assert_eq!(bk[0].0, "AC4");
        assert_eq!(bk[1].0, "FLAC");
        assert_eq!(bk[0].1.len(), 2);
    }
}

// ---- 2H-7-10c-5b：Source D' 编码载体（与 info_format_golden.tsv 的 src() 逐字符一致）----

const SRC_SEP: char = '\u{0002}';

fn hex_utf8(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.as_bytes() {
        out.push_str(&format!("{:02x}", b));
    }
    out
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok())
        .collect()
}

/// Option<&str> → hex(UTF-8) 或 "-"（resolveFull String[4] 的 kind/decoder 槽位编码）。
pub fn hex_or_dash(s: Option<&str>) -> String {
    s.map(hex_utf8).unwrap_or_else(|| "-".to_string())
}

/// Source → D' 明文编码串（JNI wire 的槽位格式）；None → "-"。内部格式：
/// hex(kind)|"-" ␂ channels ␂ rate ␂ bits ␂ bitrate ␂ average ␂ objects ␂ header
/// （␂ = U+0002，数字十进制，bool 为 "true"/"false"，kind 用 hex(UTF-8)）。
///
/// 注意：golden fixture `src()` 存的是 `hex(D' 明文)`（外层 UTF-8 hex），比本函数的
/// 返回值多一层编码；对拍前需先解外层 hex，二者并非逐字符一致。
pub fn encode_source(s: Option<&Source>) -> String {
    let Some(s) = s else {
        return "-".to_string();
    };
    [
        s.kind
            .as_deref()
            .map(hex_utf8)
            .unwrap_or_else(|| "-".to_string()),
        s.channels.to_string(),
        s.rate.to_string(),
        s.bits.to_string(),
        s.bitrate.to_string(),
        s.average.to_string(),
        s.objects.to_string(),
        s.header.to_string(),
    ]
    .join(&SRC_SEP.to_string())
}

/// D' 编码串 → Source；"-" → None。
pub fn decode_source(enc: &str) -> Option<Source> {
    if enc == "-" {
        return None;
    }
    let p: Vec<&str> = enc.split(SRC_SEP).collect();
    if p.len() != 8 {
        return None;
    }
    Some(Source {
        kind: if p[0] == "-" {
            None
        } else {
            String::from_utf8(unhex(p[0])?).ok()
        },
        channels: p[1].parse().ok()?,
        rate: p[2].parse().ok()?,
        bits: p[3].parse().ok()?,
        bitrate: p[4].parse().ok()?,
        average: p[5] == "true",
        objects: p[6].parse().ok()?,
        header: p[7] == "true",
    })
}

#[cfg(test)]
mod source_codec_tests {
    use super::*;

    fn src(
        kind: Option<&str>,
        channels: i32,
        rate: i32,
        bits: i32,
        bitrate: i64,
        average: bool,
        objects: i32,
        header: bool,
    ) -> Source {
        Source {
            kind: kind.map(str::to_string),
            channels,
            rate,
            bits,
            bitrate,
            average,
            objects,
            header,
        }
    }

    #[test]
    fn roundtrip_matches() {
        for s in [
            src(Some("AC4 IMS"), 2, 48000, 0, 768000, true, 16, true),
            src(None, 0, 0, 0, 0, false, 0, false),
            src(
                Some(""),
                i32::MAX,
                i32::MIN,
                -1,
                i64::MAX,
                true,
                i32::MIN,
                false,
            ),
            src(Some("杜比 AC4"), 8, 96000, 24, 1234567, false, 3, true),
        ] {
            let enc = encode_source(Some(&s));
            assert_eq!(decode_source(&enc).as_ref(), Some(&s));
        }
        assert_eq!(decode_source("-"), None);
        assert_eq!(encode_source(None), "-");
    }

    #[test]
    fn encoding_matches_golden_fixture_src_format() {
        // golden 行样本格式：AAC → hex 414143；数值十进制；bool "true"/"false"。
        let s = src(Some("AAC"), 2, 48000, 0, 768000, false, 0, true);
        assert_eq!(
            encode_source(Some(&s)),
            "414143\u{0002}2\u{0002}48000\u{0002}0\u{0002}768000\u{0002}false\u{0002}0\u{0002}true"
        );
        // null kind 的 golden 行以 "-" 开头。
        let s2 = src(None, 2, 48000, 16, 128000, true, 0, false);
        assert!(encode_source(Some(&s2)).starts_with("-\u{0002}"));
    }
}
