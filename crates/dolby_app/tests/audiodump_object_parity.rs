use dolby_app::audio_dump;
use dolby_app::audio_text::Source;
use dolby_app::object_codec::{
    decode_codec_clients, decode_extractors, encode_codec_clients, encode_extractors,
};
use dolby_app::playback_format::{decode_source, encode_source};

const FS: char = '\u{0002}';
const RS: char = '\u{0003}';
const GS: char = '\u{001d}';
const NULL: &str = "<null>";
const GOLDEN: &str = include_str!("data/audiodump_object_golden.tsv");

fn from_hex(s: &str) -> String {
    assert_eq!(s.len() % 2, 0);
    let bytes = (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect::<Vec<u8>>();
    String::from_utf8(bytes).unwrap()
}

fn cc_encode_args(s: &str) -> String {
    let raw = from_hex(s);
    let p: Vec<&str> = raw.split(GS).collect();
    assert_eq!(p.len(), 4, "cc encode args must have 4 GS parts");
    let n: usize = p[0].parse().unwrap();
    let names: Vec<String> = if n == 0 {
        Vec::new()
    } else {
        p[1].split(RS).map(str::to_string).collect()
    };
    assert_eq!(names.len(), n);
    encode_codec_clients(&audio_dump::CodecClients {
        names,
        signature: p[2].to_string(),
        foreign_vendor_ac4: p[3].parse().unwrap(),
    })
}

fn ex_encode_args(s: &str) -> String {
    let raw = from_hex(s);
    let p: Vec<&str> = raw.split(GS).collect();
    assert!(p.len() >= 2);
    let system: i32 = p[0].parse().unwrap();
    let owner_count: usize = p[1].parse().unwrap();
    let owner_parts: Vec<&str> = p[2..].iter().copied().filter(|s| !s.is_empty()).collect();
    assert_eq!(owner_parts.len(), owner_count);
    let mut active = std::collections::BTreeMap::new();
    for part in owner_parts {
        let f: Vec<&str> = part.split(RS).collect();
        assert!(f.len() >= 2);
        let owner: i32 = f[0].parse().unwrap();
        let m: usize = f[1].parse().unwrap();
        assert_eq!(f.len(), 2 + m);
        let list: Vec<Source> = f[2..]
            .iter()
            .map(|d| decode_source(d).expect("source D′ in args must be valid"))
            .collect();
        active.insert(owner, list);
    }
    encode_extractors(&audio_dump::Extractors { system, active })
}

#[test]
fn golden_object_wire_fixture_all_rows_match_raw_plaintext() {
    let mut checked = 0usize;
    let mut required = std::collections::BTreeSet::new();
    for (i, line) in GOLDEN.lines().enumerate() {
        let line_no = i + 1;
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 3, "line {line_no}: expected 3 tab columns");
        let (method, args, expected) = (cols[0], cols[1], cols[2]);
        let actual = match method {
            "encode_codec_clients" => Some(cc_encode_args(args)),
            "decode_codec_clients" => decode_codec_clients(args).map(|c| encode_codec_clients(&c)),
            "encode_extractors" => Some(ex_encode_args(args)),
            "decode_extractors" => decode_extractors(args).map(|e| encode_extractors(&e)),
            "unique_extractor" => {
                let (wire, owner) = args
                    .rsplit_once(FS)
                    .expect("unique_extractor needs FS + owner");
                let owner: i32 = owner.parse().unwrap();
                decode_extractors(wire).map(|e| match audio_dump::unique_extractor(&e, owner) {
                    Some(src) => encode_source(Some(&src)),
                    None => "-".to_string(),
                })
            }
            "system_has_active" => Some(
                decode_extractors(args)
                    .is_some_and(|e| audio_dump::system_has_active(&e))
                    .to_string(),
            ),
            other => panic!("line {line_no}: unknown method {other:?}"),
        };
        let expected_opt = if expected == NULL {
            None
        } else {
            Some(expected.to_string())
        };
        assert_eq!(
            actual, expected_opt,
            "line {line_no} method={method} args={args:?} expected={expected:?}"
        );
        required.insert(method);
        checked += 1;
    }
    for method in [
        "encode_codec_clients",
        "decode_codec_clients",
        "encode_extractors",
        "decode_extractors",
        "unique_extractor",
        "system_has_active",
    ] {
        assert!(required.contains(method), "missing fixture method {method}");
    }
    assert!(checked > 100, "fixture too small: {checked}");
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

fn random_source(r: &mut Lcg) -> Source {
    let kind_choice = r.next() % 4;
    Source {
        kind: match kind_choice {
            0 => None,
            1 => Some("ac4".to_string()),
            2 => Some(format!("name\u{2}{}", (r.next() % 1000) as i32)),
            _ => Some("🎵名字\u{0000}".to_string()),
        },
        channels: (r.next() % 33) as i32 - 16,
        rate: (r.next() % 192001) as i32,
        bits: (r.next() % 65) as i32,
        bitrate: (r.next() % 2_000_000) as i64 - 1_000_000,
        average: r.next() & 1 == 1,
        objects: (r.next() % 17) as i32,
        header: r.next() & 1 == 1,
    }
}

#[test]
fn property_codec_clients_roundtrip_idempotence() {
    let mut r = Lcg(0xcc1_5eed);
    for _ in 0..64 {
        let n = (r.next() % 6) as usize;
        let names = (0..n)
            .map(|_| match r.next() % 3 {
                0 => "".to_string(),
                1 => format!("c2.dolby.{}", r.next() % 999),
                _ => "签名🎵\u{2}\u{0}".to_string(),
            })
            .collect();
        let c = audio_dump::CodecClients {
            names,
            signature: match r.next() % 2 {
                0 => "".to_string(),
                _ => format!("sig{}", (r.next() % 999) as i32 - 500),
            },
            foreign_vendor_ac4: (r.next() % 7) as i32 - 3,
        };
        let w = encode_codec_clients(&c);
        let d = decode_codec_clients(&w).expect("valid CC1");
        assert_eq!(encode_codec_clients(&d), w);
    }
}

#[test]
fn property_extractors_roundtrip_idempotence() {
    let mut r = Lcg(0xe31_5eed);
    for _ in 0..48 {
        let count = (r.next() % 5) as usize;
        let mut active = std::collections::BTreeMap::new();
        for _ in 0..count {
            let owner = (r.next() % 200) as i32 - 100;
            let m = (r.next() % 4) as usize;
            active.insert(owner, (0..m).map(|_| random_source(&mut r)).collect());
        }
        let e = audio_dump::Extractors {
            system: (r.next() % 21) as i32 - 10,
            active,
        };
        let w = encode_extractors(&e);
        let d = decode_extractors(&w).expect("valid EX1");
        assert_eq!(encode_extractors(&d), w);
    }
}

#[test]
fn property_mutations_never_panic_and_reject_injected_separators() {
    let c = audio_dump::CodecClients {
        names: vec!["a\u{2}b".to_string(), "".to_string()],
        signature: "签名\u{2}🎵".to_string(),
        foreign_vendor_ac4: 2,
    };
    let cc = encode_codec_clients(&c);
    let e = audio_dump::Extractors {
        system: 1,
        active: [(2, vec![random_source(&mut Lcg(42))])]
            .into_iter()
            .collect(),
    };
    let ex = encode_extractors(&e);
    for w in [&cc, &ex] {
        for i in 0..w.len() {
            let _ = decode_codec_clients(&w[..i]);
            let _ = decode_extractors(&w[..i]);
            let mut mutated = w.clone();
            mutated.replace_range(i..i, "\u{2}");
            let _ = decode_codec_clients(&mutated);
            let _ = decode_extractors(&mutated);
        }
    }
    assert_eq!(decode_codec_clients(&format!("{cc}{FS}0")), None);
    assert_eq!(decode_extractors(&format!("{ex}{FS}0")), None);
    assert_eq!(decode_extractors("EX1\u{2}1\u{2}01\u{2}0"), None);
    assert_eq!(decode_extractors("EX1\u{2}1\u{2}+1\u{2}0"), None);
}
