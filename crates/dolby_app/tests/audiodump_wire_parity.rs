use dolby_app::audio_dump;
use dolby_app::playing::Playing;
use dolby_app::playing_codec::{
    decode_playing, decode_playings, encode_playing, encode_playings, parse_main,
};

const FS: char = '\u{0002}';
const RS: char = '\u{0003}';
const GOLDEN: &str = include_str!("data/audiodump_wire_golden.tsv");

fn from_hex(s: &str) -> String {
    assert_eq!(s.len() % 2, 0);
    let bytes = (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect::<Vec<u8>>();
    String::from_utf8(bytes).unwrap()
}

fn object_from_fields(s: &str) -> Playing {
    let t: Vec<&str> = s.split(FS).collect();
    assert_eq!(t.len(), 16, "encoded input object must have 16 fields");
    Playing {
        thread_type: t[0].parse().unwrap(),
        thread_rate: t[1].parse().unwrap(),
        hal_format: t[2].parse().unwrap(),
        hal_mask: t[3].parse().unwrap(),
        devices: t[4].parse().unwrap(),
        pid: t[5].parse().unwrap(),
        uid: t[6].parse().unwrap(),
        session: t[7].parse().unwrap(),
        id: t[8].parse().unwrap(),
        port: t[9].parse().unwrap(),
        format: t[10].parse().unwrap(),
        mask: t[11].parse().unwrap(),
        rate: t[12].parse().unwrap(),
        usage: t[13].parse().unwrap(),
        muted: t[14].parse().unwrap(),
        dap: t[15].parse().unwrap(),
    }
}

fn actual(method: &str, args: &str) -> Option<String> {
    match method {
        "encode_playing" => Some(encode_playing(&object_from_fields(args))),
        "decode_playing" => decode_playing(args).map(|p| encode_playing(&p)),
        "encode_playings" => {
            let list = if args.is_empty() {
                Vec::new()
            } else {
                args.split(RS).map(object_from_fields).collect()
            };
            Some(encode_playings(&list))
        }
        "decode_playings" => decode_playings(args).map(|v| encode_playings(&v)),
        "key" => decode_playing(args).map(|p| audio_dump::key(&p)),
        "main" => decode_playings(args).map(|v| {
            audio_dump::main(&v)
                .map(encode_playing)
                .unwrap_or_else(|| "-".to_string())
        }),
        "parse" => Some(encode_playings(&audio_dump::parse(&from_hex(args)))),
        "parseMain" => Some(
            parse_main(&from_hex(args))
                .map(|p| encode_playing(&p))
                .unwrap_or_else(|| "-".to_string()),
        ),
        "playerExclusive" => {
            let mut parts = args.split(FS);
            let text_hex = parts.next().unwrap();
            let pid: i32 = parts.next().unwrap().parse().unwrap();
            assert!(parts.next().is_none());
            let text = if text_hex == "-" {
                None
            } else {
                Some(from_hex(text_hex))
            };
            Some(audio_dump::player_exclusive(text.as_deref(), pid).to_string())
        }
        other => panic!("unknown fixture method {other:?}"),
    }
}

#[test]
fn golden_wire_fixture_all_rows_match_raw_plaintext() {
    let required = [
        "encode_playing",
        "decode_playing",
        "encode_playings",
        "decode_playings",
        "key",
        "main",
        "parse",
        "parseMain",
        "playerExclusive",
    ];
    let mut seen = std::collections::HashSet::new();
    let mut total = 0usize;
    for (idx, line) in GOLDEN.lines().enumerate() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        let c: Vec<&str> = line.split('\t').collect();
        assert_eq!(
            c.len(),
            3,
            "fixture line {} must have three columns",
            idx + 1
        );
        let (method, args, expected_raw) = (c[0], c[1], c[2]);
        let expected = if expected_raw == "<null>" {
            None
        } else {
            Some(expected_raw.to_string())
        };
        let got = actual(method, args);
        assert_eq!(
            got,
            expected,
            "line {} method={} args={:?}",
            idx + 1,
            method,
            args
        );
        seen.insert(method);
        total += 1;
    }
    assert!(total > 150, "golden unexpectedly small: {total}");
    for m in required {
        assert!(seen.contains(m), "golden lacks method {m}");
    }
}

struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0
    }
}

fn random_playing(r: &mut Lcg) -> Playing {
    let a = r.next();
    let b = r.next();
    Playing {
        thread_type: a as i32,
        thread_rate: (a >> 32) as i32,
        hal_format: b as i32,
        hal_mask: a as i64,
        devices: b as i64,
        pid: (b >> 32) as i32,
        uid: (a >> 13) as i32,
        session: (b >> 17) as i32,
        id: (a >> 21) as i32,
        port: (b >> 23) as i32,
        format: (a >> 29) as i32,
        mask: (b.rotate_left(17)) as i64,
        rate: (a >> 7) as i32,
        usage: (b >> 5) as i32,
        muted: (a & 1) != 0,
        dap: (b & 1) != 0,
    }
}

#[test]
fn property_encode_decode_reencode_identity() {
    let mut r = Lcg(0x2d11_7a11);
    for n in 0..=24usize {
        let mut list = Vec::new();
        for _ in 0..n {
            let p = random_playing(&mut r);
            let w = encode_playing(&p);
            assert_eq!(decode_playing(&w), Some(p.clone()));
            assert_eq!(encode_playing(&decode_playing(&w).unwrap()), w);
            list.push(p);
        }
        let w = encode_playings(&list);
        assert_eq!(decode_playings(&w), Some(list.clone()));
        assert_eq!(encode_playings(&decode_playings(&w).unwrap()), w);
        assert_eq!(w.split(FS).count(), 2 + 16 * n);
    }
}

#[test]
fn property_truncation_and_single_char_mutations_never_break_canonicality() {
    let mut r = Lcg(0x4a21_0001);
    let p = random_playing(&mut r);
    let list = vec![random_playing(&mut r), random_playing(&mut r)];
    let p1 = encode_playing(&p);
    let pl = encode_playings(&list);
    for (wire, p_wire) in [(&p1, true), (&pl, false)] {
        for (cut, _) in wire.char_indices() {
            if p_wire {
                assert_eq!(decode_playing(&wire[..cut]), None);
            } else {
                assert_eq!(decode_playings(&wire[..cut]), None);
            }
        }
        let chars: Vec<char> = wire.chars().collect();
        for i in 0..chars.len() {
            for rep in ['0', '1', '-', '+', ' ', 't', 'F', FS] {
                if rep == chars[i] {
                    continue;
                }
                let mut m = chars.clone();
                m[i] = rep;
                let s: String = m.into_iter().collect();
                if p_wire {
                    if let Some(v) = decode_playing(&s) {
                        assert_eq!(encode_playing(&v), s);
                    }
                } else if let Some(v) = decode_playings(&s) {
                    assert_eq!(encode_playings(&v), s);
                }
            }
        }
    }
}

#[test]
fn property_separator_and_count_injection_is_rejected() {
    let mut r = Lcg(0x5e9a_707a);
    let p = random_playing(&mut r);
    let p1 = encode_playing(&p);
    let payload = p1.split_once(FS).unwrap().1;
    let bad = [
        format!("{p1}{FS}"),
        format!("{p1}{FS}0"),
        format!("PL1{FS}1{FS}{payload}{FS}0"),
        format!("PL1{FS}1{FS}{payload}{FS}{payload}"),
        format!("PL1{FS}01{FS}{payload}"),
        format!("PL1{FS}+1{FS}{payload}"),
        format!("PL1{FS}-1{FS}{payload}"),
        format!("PL1{FS}1{FS}{payload}{FS}{FS}"),
        format!("PL1{FS}0{FS}{payload}"),
    ];
    for s in bad {
        assert!(
            decode_playings(&s).is_none() || s.starts_with("PL1\u{2}0"),
            "{s:?}"
        );
        assert_eq!(decode_playings(&s), None);
    }
    assert_eq!(decode_playing(&format!("{p1}{FS}0")), None);
    assert_eq!(decode_playing(&p1.replacen("P1", "P1 ", 1)), None);
}
