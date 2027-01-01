#![doc = include_str!("wire_format.md")]

use crate::audio_dump;
use crate::playing::Playing;

const FS: char = '\u{0002}';

fn push_i32(out: &mut String, v: i32) {
    out.push(FS);
    out.push_str(&v.to_string());
}

fn push_i64(out: &mut String, v: i64) {
    out.push(FS);
    out.push_str(&v.to_string());
}

fn push_bool(out: &mut String, v: bool) {
    out.push(FS);
    out.push_str(if v { "true" } else { "false" });
}

fn append_fields(out: &mut String, p: &Playing) {
    push_i32(out, p.thread_type);
    push_i32(out, p.thread_rate);
    push_i32(out, p.hal_format);
    push_i64(out, p.hal_mask);
    push_i64(out, p.devices);
    push_i32(out, p.pid);
    push_i32(out, p.uid);
    push_i32(out, p.session);
    push_i32(out, p.id);
    push_i32(out, p.port);
    push_i32(out, p.format);
    push_i64(out, p.mask);
    push_i32(out, p.rate);
    push_i32(out, p.usage);
    push_bool(out, p.muted);
    push_bool(out, p.dap);
}

/// Encode a single Playing as a P1 wire string (plaintext D′, never hex wrapped).
pub fn encode_playing(p: &Playing) -> String {
    let mut out = String::from("P1");
    append_fields(&mut out, p);
    out
}

fn canonical_signed(s: &str) -> bool {
    let b = s.as_bytes();
    if b.is_empty() {
        return false;
    }
    let start = usize::from(b[0] == b'-');
    if start == b.len() || !b[start..].iter().all(u8::is_ascii_digit) {
        return false;
    }
    // One optional minus only, never a plus; zero only in its unsigned form;
    // no leading zeros for magnitudes longer than one digit.
    if start == 1 && b[start] == b'0' {
        return false;
    }
    if b.len() - start > 1 && b[start] == b'0' {
        return false;
    }
    true
}

fn parse_i32_token(s: &str) -> Option<i32> {
    canonical_signed(s).then(|| s.parse::<i32>().ok())?
}

fn parse_i64_token(s: &str) -> Option<i64> {
    canonical_signed(s).then(|| s.parse::<i64>().ok())?
}

fn parse_bool_token(s: &str) -> Option<bool> {
    match s {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn parse_count(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    if b.is_empty() || !b.iter().all(u8::is_ascii_digit) || (b.len() > 1 && b[0] == b'0') {
        return None;
    }
    let n = s.parse::<u32>().ok()?;
    if n > i32::MAX as u32 {
        return None;
    }
    Some(n as usize)
}

fn decode_fields(tokens: &[&str]) -> Option<Playing> {
    if tokens.len() != 16 {
        return None;
    }
    Some(Playing {
        thread_type: parse_i32_token(tokens[0])?,
        thread_rate: parse_i32_token(tokens[1])?,
        hal_format: parse_i32_token(tokens[2])?,
        hal_mask: parse_i64_token(tokens[3])?,
        devices: parse_i64_token(tokens[4])?,
        pid: parse_i32_token(tokens[5])?,
        uid: parse_i32_token(tokens[6])?,
        session: parse_i32_token(tokens[7])?,
        id: parse_i32_token(tokens[8])?,
        port: parse_i32_token(tokens[9])?,
        format: parse_i32_token(tokens[10])?,
        mask: parse_i64_token(tokens[11])?,
        rate: parse_i32_token(tokens[12])?,
        usage: parse_i32_token(tokens[13])?,
        muted: parse_bool_token(tokens[14])?,
        dap: parse_bool_token(tokens[15])?,
    })
}

/// Decode P1 strictly. Any malformed/non-canonical input returns None.
pub fn decode_playing(s: &str) -> Option<Playing> {
    let mut it = s.split(FS);
    if it.next()? != "P1" {
        return None;
    }
    let tokens: Vec<&str> = it.collect();
    decode_fields(&tokens)
}

/// Encode a list as PL1 plaintext wire; n == 0 is `PL1` FS `0`.
pub fn encode_playings(ps: &[Playing]) -> String {
    let mut out = format!("PL1{FS}{}", ps.len());
    for p in ps {
        append_fields(&mut out, p);
    }
    out
}

/// Decode PL1 strictly, preserving order and duplicates.
pub fn decode_playings(s: &str) -> Option<Vec<Playing>> {
    let mut it = s.split(FS);
    if it.next()? != "PL1" {
        return None;
    }
    let n = parse_count(it.next()?)?;
    let tokens: Vec<&str> = it.collect();
    if tokens.len() != n.checked_mul(16)? {
        return None;
    }
    let mut out = Vec::with_capacity(n);
    for chunk in tokens.chunks_exact(16) {
        out.push(decode_fields(chunk)?);
    }
    Some(out)
}

/// Fused equivalent of `audio_dump::main(&audio_dump::parse(dump)[..]).cloned()`.
pub fn parse_main(dump: &str) -> Option<Playing> {
    audio_dump::main(&audio_dump::parse(dump)).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extreme() -> Playing {
        Playing {
            thread_type: i32::MIN,
            thread_rate: i32::MAX,
            hal_format: i32::MIN,
            hal_mask: i64::MIN,
            devices: i64::MAX,
            pid: i32::MAX,
            uid: -1,
            session: i32::MIN,
            id: -2,
            port: 0,
            format: -1,
            mask: i64::MIN,
            rate: 192_000,
            usage: 1,
            muted: true,
            dap: false,
        }
    }

    fn zero_tokens() -> Vec<String> {
        let mut v = vec!["0".to_string(); 14];
        v.push("false".to_string());
        v.push("false".to_string());
        v
    }

    fn p1_from(fields: &[String]) -> String {
        format!("P1{FS}{}", fields.join(&FS.to_string()))
    }

    fn pl1_from(fields: &[String]) -> String {
        format!("PL1{FS}1{FS}{}", fields.join(&FS.to_string()))
    }

    #[test]
    fn p1_all_zero_roundtrip_exact() {
        let p = Playing::default();
        let mut exp = String::from("P1");
        for _ in 0..14 {
            exp.push(FS);
            exp.push('0');
        }
        exp.push_str(&format!("{FS}false{FS}false"));
        assert_eq!(encode_playing(&p), exp);
        assert_eq!(decode_playing(&exp), Some(p.clone()));
        assert_eq!(encode_playing(&decode_playing(&exp).unwrap()), exp);
    }

    #[test]
    fn p1_i32_i64_extremes_and_negatives_roundtrip() {
        for p in [
            Playing {
                thread_type: i32::MIN,
                thread_rate: i32::MAX,
                hal_mask: i32::MIN as i64,
                devices: i32::MAX as i64,
                pid: -1,
                uid: -2,
                session: -3,
                id: -4,
                port: -5,
                format: -6,
                mask: -7,
                rate: i32::MIN,
                usage: i32::MAX,
                ..Default::default()
            },
            extreme(),
        ] {
            let w = encode_playing(&p);
            assert_eq!(decode_playing(&w), Some(p.clone()));
            assert_eq!(encode_playing(&decode_playing(&w).unwrap()), w);
        }
    }

    #[test]
    fn p1_bool_combinations_roundtrip() {
        for (muted, dap) in [(false, false), (false, true), (true, false), (true, true)] {
            let p = Playing {
                muted,
                dap,
                ..extreme()
            };
            let w = encode_playing(&p);
            let tokens: Vec<&str> = w.split(FS).collect();
            assert_eq!(tokens.len(), 17);
            assert_eq!(tokens[15], if muted { "true" } else { "false" });
            assert_eq!(tokens[16], if dap { "true" } else { "false" });
            assert_eq!(decode_playing(&w).unwrap(), p);
        }
    }

    #[test]
    fn pl1_empty_single_many_roundtrip_and_order() {
        assert_eq!(encode_playings(&[]), format!("PL1{FS}0"));
        assert_eq!(decode_playings(&format!("PL1{FS}0")), Some(vec![]));
        let one = vec![Playing::default()];
        let w1 = encode_playings(&one);
        assert_eq!(decode_playings(&w1), Some(one));
        let many = vec![
            Playing::default(),
            extreme(),
            Playing {
                muted: true,
                dap: true,
                id: 99,
                ..extreme()
            },
        ];
        let w = encode_playings(&many);
        assert_eq!(w.split(FS).count(), 2 + 16 * many.len());
        assert_eq!(decode_playings(&w), Some(many.clone()));
        assert_eq!(encode_playings(&decode_playings(&w).unwrap()), w);
    }

    #[test]
    fn p1_rejects_structure_errors() {
        let z = zero_tokens();
        let mut extra = z.clone();
        extra.push("0".into());
        let mut short = z.clone();
        short.pop();
        for bad in [
            String::new(),
            format!("P2{FS}{}", z.join(&FS.to_string())),
            "P1".to_string(),
            "P2".to_string(),
            p1_from(&short),
            p1_from(&extra),
            format!("{}{}", p1_from(&z), FS),
        ] {
            assert_eq!(decode_playing(&bad), None, "{bad:?}");
        }
        let g = format!("{FS}{}", z.join(&FS.to_string()));
        assert_eq!(decode_playing(&g), None);
    }

    #[test]
    fn p1_rejects_noncanonical_and_overflow_integers() {
        for bad in [
            "+0",
            "00",
            "01",
            "-0",
            " 0",
            "0 ",
            "",
            "2147483648",
            "-2147483649",
            "+2147483647",
            "١",
        ] {
            let mut f = zero_tokens();
            f[0] = bad.into();
            assert_eq!(decode_playing(&p1_from(&f)), None, "i32 {bad:?}");
        }
        // Values outside i32 but inside i64 are canonical i64 and must parse.
        for value in ["2147483648", "-2147483649", "2147483647"] {
            let mut f = zero_tokens();
            f[4] = value.into();
            assert!(
                decode_playing(&p1_from(&f)).is_some(),
                "canonical i64 {value}"
            );
        }
        for bad in ["+0", "00", "01", "-0", " 0", "0 ", "", "+2147483647", "١"] {
            let mut f = zero_tokens();
            f[4] = bad.into();
            assert_eq!(decode_playing(&p1_from(&f)), None, "i64 {bad:?}");
        }
        for bad in [
            "9223372036854775808",
            "-9223372036854775809",
            "92233720368547758070",
        ] {
            let mut f = zero_tokens();
            f[4] = bad.into();
            assert_eq!(decode_playing(&p1_from(&f)), None);
        }
    }

    #[test]
    fn p1_rejects_bad_booleans_and_separators_in_tokens() {
        for bad in ["TRUE", "FALSE", "True", "False", "yes", "1", ""] {
            let mut f = zero_tokens();
            f[14] = bad.into();
            assert_eq!(decode_playing(&p1_from(&f)), None);
            let mut f = zero_tokens();
            f[15] = bad.into();
            assert_eq!(decode_playing(&p1_from(&f)), None);
        }
        // An embedded separator always changes the token count or yields an empty token.
        let mut f = zero_tokens();
        f[0] = format!("0{FS}0");
        assert_eq!(decode_playing(&p1_from(&f)), None);
    }

    #[test]
    fn pl1_rejects_count_syntax_and_mismatch() {
        let f = zero_tokens();
        let fsn = f.join(&FS.to_string());
        for bad in [
            String::new(),
            "PL1".into(),
            format!("PL2{FS}0"),
            format!("PL1{FS}"),
            format!("PL1{FS}-1"),
            format!("PL1{FS}-0"),
            format!("PL1{FS}+0"),
            format!("PL1{FS}00"),
            format!("PL1{FS}01"),
            format!("PL1{FS} 0"),
            format!("PL1{FS}2147483648"),
            format!("PL1{FS}4294967295"),
            format!("PL1{FS}999999999999999999999999"),
            format!("PL1{FS}0{FS}"),
            format!("PL1{FS}0{FS}0"),
            format!("PL1{FS}1"),
            format!("PL1{FS}2{FS}{fsn}"),
            format!("PL1{FS}1{FS}{fsn}{FS}0"),
        ] {
            assert_eq!(decode_playings(&bad), None, "{bad:?}");
        }
    }

    #[test]
    fn pl1_rejects_invalid_inner_records() {
        let mut f = zero_tokens();
        f[15] = "TRUE".into();
        assert_eq!(decode_playings(&pl1_from(&f)), None);
        let mut f = zero_tokens();
        f[12] = "2147483648".into();
        assert_eq!(decode_playings(&pl1_from(&f)), None);
        // put a P1 tag inside a PL1 record: wrong field type/token position.
        let mut f = zero_tokens();
        f[0] = "P1".into();
        assert_eq!(decode_playings(&pl1_from(&f)), None);
    }

    #[test]
    fn pl1_rejects_nested_count_injection() {
        let fsn = zero_tokens().join(&FS.to_string());
        let bad = format!("PL1{FS}1{FS}{fsn}{FS}1{FS}{fsn}");
        assert_eq!(decode_playings(&bad), None);
        let bad2 = format!("PL1{FS}1{FS}{fsn}{FS}0");
        assert_eq!(decode_playings(&bad2), None);
    }

    #[test]
    fn parse_main_matches_separate_parse_then_main() {
        let one = "Output thread 0x7f12, name AudioOut_1A, tid 123, type 0 (MIXER)\n  Sample rate: 48000\n  HAL format: 0x2\n  Channel mask: 0x3\n  Output devices: 0x2\n  Tracks:\n  1 yes 1234/ 1001 42 0 A 0x1 01000000 00000003 48000 16 1 0 0.5\n";
        let two =
            format!("{one}  2 yes 2345/ 1002 43 1 B 0x1 02000000 00000003 48000 16 1 0 -inf\n");
        let mut saw_some = false;
        for dump in [
            "",
            "\n\n",
            "garbage",
            one,
            &two,
            "Output thread 0x1, name X, tid 1, type 3 (MMAP)\n  1 yes 1/ 2 3 4 A 0x1 01000000 00000003 48000 16 1 0 0.5\n",
        ] {
            let fused = parse_main(dump);
            let separate = audio_dump::main(&audio_dump::parse(dump)).cloned();
            assert_eq!(fused, separate);
            saw_some |= fused.is_some();
        }
        assert!(saw_some, "corpus must exercise a non-None main");
    }

    #[test]
    fn pl1_reencode_is_idempotent_and_extreme_fields_keep_positions() {
        let p = extreme();
        let w = encode_playings(&[p.clone()]);
        let back = decode_playings(&w).unwrap();
        assert_eq!(back[0].thread_type, i32::MIN);
        assert_eq!(back[0].thread_rate, i32::MAX);
        assert_eq!(back[0].hal_mask, i64::MIN);
        assert_eq!(back[0].devices, i64::MAX);
        assert_eq!(back[0].mask, i64::MIN);
        assert!(back[0].muted);
        assert!(!back[0].dap);
        assert_eq!(encode_playings(&back), w);
    }
}
