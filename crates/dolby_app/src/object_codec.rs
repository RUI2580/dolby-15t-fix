//! D′ object family v1 for 4b: CC1 (`CodecClients`) and EX1 (`Extractors`).
//! Normative grammar: `crates/dolby_app/src/wire_format.md`.
//! Hand-written wire, no JSON/serde, zero dependencies.

use std::collections::BTreeMap;

use crate::audio_dump::{CodecClients, Extractors};
use crate::audio_text::Source;
use crate::playback_format::{decode_source, encode_source};

const FS: char = '\u{0002}';
const FS_STR: &str = "\u{0002}";

fn canonical_signed(s: &str) -> Option<i64> {
    if s.is_empty() {
        return None;
    }
    let (neg, digits) = if let Some(rest) = s.strip_prefix('-') {
        (true, rest)
    } else {
        (false, s)
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if digits.len() > 1 && digits.starts_with('0') {
        return None;
    }
    if digits == "0" && neg {
        return None;
    }
    s.parse::<i64>().ok()
}

fn canonical_i32(s: &str) -> Option<i32> {
    let v = canonical_signed(s)?;
    i32::try_from(v).ok()
}

fn canonical_count(s: &str) -> Option<usize> {
    let v = canonical_signed(s)?;
    if v < 0 {
        return None;
    }
    usize::try_from(v).ok()
}

fn hex_utf8(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.as_bytes() {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn dec_hex_utf8(s: &str) -> Option<String> {
    if s.len() % 2 != 0 {
        return None;
    }
    if !s
        .bytes()
        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return None;
    }
    let bytes: Vec<u8> = (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect::<Option<Vec<u8>>>()?;
    String::from_utf8(bytes).ok()
}

/// `CodecClients` → CC1 plaintext.
pub fn encode_codec_clients(c: &CodecClients) -> String {
    let mut parts: Vec<String> = Vec::with_capacity(c.names.len() + 4);
    parts.push("CC1".to_string());
    parts.push(c.names.len().to_string());
    for name in &c.names {
        parts.push(hex_utf8(name));
    }
    parts.push(hex_utf8(&c.signature));
    parts.push(c.foreign_vendor_ac4.to_string());
    parts.join(FS_STR)
}

/// CC1 plaintext → `CodecClients`; invalid input → `None`.
pub fn decode_codec_clients(s: &str) -> Option<CodecClients> {
    let t: Vec<&str> = s.split(FS).collect();
    if t.first().copied() != Some("CC1") {
        return None;
    }
    let n = canonical_count(t.get(1).copied()?)?;
    if n.checked_add(4)? != t.len() {
        return None;
    }
    let mut names = Vec::with_capacity(n);
    for tok in &t[2..2 + n] {
        names.push(dec_hex_utf8(tok)?);
    }
    let signature = dec_hex_utf8(t[2 + n])?;
    let foreign_vendor_ac4 = canonical_i32(t[3 + n])?;
    Some(CodecClients {
        names,
        signature,
        foreign_vendor_ac4,
    })
}

/// `Extractors` → EX1 plaintext (owners ascending via `BTreeMap`).
pub fn encode_extractors(e: &Extractors) -> String {
    let mut parts: Vec<String> = Vec::new();
    parts.push("EX1".to_string());
    parts.push(e.system.to_string());
    let source_count: usize = e.active.values().map(Vec::len).sum();
    parts.push(e.active.len().to_string());
    for (&owner, list) in &e.active {
        parts.push(owner.to_string());
        parts.push(list.len().to_string());
        for src in list {
            parts.push(hex_utf8(&encode_source(Some(src))));
        }
    }
    debug_assert_eq!(parts.len(), 3 + 2 * e.active.len() + source_count);
    parts.join(FS_STR)
}

/// EX1 plaintext → `Extractors`; invalid input → `None`.
pub fn decode_extractors(s: &str) -> Option<Extractors> {
    let t: Vec<&str> = s.split(FS).collect();
    if t.first().copied() != Some("EX1") {
        return None;
    }
    let system = canonical_i32(t.get(1).copied()?)?;
    let owner_count = canonical_count(t.get(2).copied()?)?;
    let mut idx = 3usize;
    let mut active: BTreeMap<i32, Vec<Source>> = BTreeMap::new();
    let mut prev_owner: Option<i32> = None;
    for _ in 0..owner_count {
        let owner = canonical_i32(t.get(idx).copied()?)?;
        if prev_owner.is_some_and(|p| owner <= p) {
            return None;
        }
        prev_owner = Some(owner);
        idx += 1;
        let m = canonical_count(t.get(idx).copied()?)?;
        idx += 1;
        let end = idx.checked_add(m)?;
        if end > t.len() {
            return None;
        }
        let mut list = Vec::with_capacity(m);
        for tok in &t[idx..end] {
            let dprime = dec_hex_utf8(tok)?;
            list.push(decode_source(&dprime)?);
        }
        active.insert(owner, list);
        idx = end;
    }
    if idx != t.len() {
        return None;
    }
    Some(Extractors { system, active })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cc(names: &[&str], signature: &str, foreign: i32) -> CodecClients {
        CodecClients {
            names: names.iter().map(|s| (*s).to_string()).collect(),
            signature: signature.to_string(),
            foreign_vendor_ac4: foreign,
        }
    }

    fn source(kind: Option<&str>, channels: i32, bitrate: i64) -> Source {
        Source {
            kind: kind.map(str::to_string),
            channels,
            rate: 48000,
            bits: 16,
            bitrate,
            average: true,
            objects: 6,
            header: false,
        }
    }

    fn ex(system: i32, entries: &[(i32, Vec<Source>)]) -> Extractors {
        Extractors {
            system,
            active: entries.iter().cloned().collect(),
        }
    }

    #[test]
    fn cc1_empty_roundtrip() {
        let c = cc(&[], "", 0);
        assert_eq!(encode_codec_clients(&c), "CC1\u{2}0\u{2}\u{2}0");
        assert_eq!(decode_codec_clients(&encode_codec_clients(&c)), Some(c));
    }

    #[test]
    fn cc1_names_order_duplicates_and_empty_strings() {
        let c = cc(
            &["", "c2.dolby.ac4.decoder", "", "c2.dolby.ac4.decoder"],
            "sig",
            2,
        );
        let w = encode_codec_clients(&c);
        assert_eq!(w.split(FS).count(), 8);
        assert_eq!(decode_codec_clients(&w), Some(c.clone()));
        assert_eq!(encode_codec_clients(&decode_codec_clients(&w).unwrap()), w);
    }

    #[test]
    fn cc1_unicode_emoji_and_control_chars_in_signature() {
        let c = cc(&["名字", "a\nb\rc"], "签名🎵\u{0002}\u{0000}", -7);
        let w = encode_codec_clients(&c);
        assert_eq!(decode_codec_clients(&w), Some(c.clone()));
        assert_eq!(encode_codec_clients(&decode_codec_clients(&w).unwrap()), w);
    }

    #[test]
    fn cc1_foreign_vendor_ac4_extremes() {
        for v in [i32::MIN, -1, 0, 1, i32::MAX] {
            let c = cc(&["x"], "", v);
            assert_eq!(decode_codec_clients(&encode_codec_clients(&c)), Some(c));
        }
    }

    #[test]
    fn cc1_rejects_bad_tags_counts_and_tokens() {
        let valid = encode_codec_clients(&cc(&["a"], "s", 1));
        for bad in [
            "".to_string(),
            "CC1".to_string(),
            "CC2\u{2}1\u{2}61\u{2}73\u{2}1".to_string(),
            format!("{valid}{FS}"),
            format!("{valid}{FS}0"),
            "CC1\u{2}-1\u{2}\u{2}0".to_string(),
            "CC1\u{2}00\u{2}\u{2}0".to_string(),
            "CC1\u{2}+1\u{2}61\u{2}\u{2}0".to_string(),
            "CC1\u{2}2147483648\u{2}\u{2}0".to_string(),
            "CC1\u{2}1\u{2}61\u{2}\u{2}2147483648".to_string(),
            "CC1\u{2}1\u{2}-\u{2}\u{2}0".to_string(),
            "CC1\u{2}1\u{2}6\u{2}\u{2}0".to_string(),
            "CC1\u{2}1\u{2}61\u{2}FF\u{2}0".to_string(),
            "CC1\u{2}1\u{2}61\u{2}\u{2}-0".to_string(),
        ] {
            assert_eq!(decode_codec_clients(&bad), None, "{bad:?}");
        }
    }

    #[test]
    fn ex1_empty_active_roundtrip() {
        for system in [i32::MIN, -1, 0, 1, i32::MAX] {
            let e = ex(system, &[]);
            assert_eq!(encode_extractors(&e), format!("EX1{FS}{system}{FS}0"));
            assert_eq!(decode_extractors(&encode_extractors(&e)), Some(e));
        }
    }

    #[test]
    fn ex1_multi_owner_sorted_and_source_extremes() {
        let s = source(Some("ac4 🔊\u{2}x"), i32::MIN, i64::MAX);
        let e = ex(
            -1,
            &[
                (i32::MIN, vec![]),
                (-5, vec![source(None, 0, i64::MIN)]),
                (i32::MAX, vec![s.clone(), s]),
            ],
        );
        let w = encode_extractors(&e);
        assert_eq!(decode_extractors(&w), Some(e.clone()));
        assert_eq!(encode_extractors(&decode_extractors(&w).unwrap()), w);
    }

    #[test]
    fn ex1_rejects_bad_tags_counts_order_and_hex() {
        let e = ex(7, &[(10, vec![source(Some("ac3"), 2, 0)]), (20, vec![])]);
        let valid = encode_extractors(&e);
        let src_hex = valid.split(FS).nth(6).unwrap();
        for bad in [
            "".to_string(),
            "EX1".to_string(),
            format!("EX2{FS}7{FS}0"),
            format!("{valid}{FS}"),
            format!("EX1{FS}+7{FS}0"),
            format!("EX1{FS}7{FS}-1"),
            format!("EX1{FS}7{FS}01"),
            format!("EX1{FS}7{FS}2{FS}10{FS}1{FS}{src_hex}"),
            format!("EX1{FS}7{FS}2{FS}20{FS}0{FS}10{FS}0"),
            format!("EX1{FS}7{FS}1{FS}10{FS}1{FS}-"),
            format!("EX1{FS}7{FS}1{FS}10{FS}1{FS}FF"),
            format!("EX1{FS}7{FS}1{FS}10{FS}0{FS}0"),
        ] {
            assert_eq!(decode_extractors(&bad), None, "{bad:?}");
        }
    }

    #[test]
    fn ex1_nested_fs_inside_source_is_hex_safe() {
        let e = ex(1, &[(2, vec![source(Some("a\u{2}b\u{3}c"), 3, -1)])]);
        let w = encode_extractors(&e);
        assert_eq!(w.split(FS).count(), 3 + 2 * 1 + 1);
        assert_eq!(decode_extractors(&w), Some(e));
    }

    #[test]
    fn codec_clients_and_extractors_never_wrap_outer_hex() {
        let c = cc(&["a"], "s", -1);
        assert!(encode_codec_clients(&c).starts_with("CC1\u{2}"));
        let e = ex(9, &[(1, vec![source(None, 1, 0)])]);
        assert!(encode_extractors(&e).starts_with("EX1\u{2}"));
    }

    #[test]
    fn idempotent_reencode() {
        for c in [
            cc(&[], "", i32::MIN),
            cc(&["a", "a", ""], "sig\u{2}", i32::MAX),
        ] {
            let w = encode_codec_clients(&c);
            assert_eq!(encode_codec_clients(&decode_codec_clients(&w).unwrap()), w);
        }
        for e in [
            ex(-1, &[]),
            ex(
                i32::MAX,
                &[(-1, vec![]), (0, vec![source(Some("x"), 2, 42)])],
            ),
        ] {
            let w = encode_extractors(&e);
            assert_eq!(encode_extractors(&decode_extractors(&w).unwrap()), w);
        }
    }
}
