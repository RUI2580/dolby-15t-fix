//! Java 黄金 fixture 逐位对拍：AudioNames / AudioText / PlaybackFormat / Playing.channels。
//! fixture 由 tools/gen_info_format_fixture.java 直接调 Java 类生成。

use dolby_app::audio_dump::{self, CodecClients, Extractors};
use dolby_app::audio_names;
use dolby_app::audio_text::{self, AudioText, Source};
use dolby_app::playback_format::{self, ByKind, PlaybackFormat};
use dolby_app::playing::Playing;
use std::collections::HashMap;

const SEP1: char = '\u{0001}';
const SEP2: char = '\u{0002}';

fn dec_token(t: &str) -> Option<String> {
    if t == "-" {
        return None;
    }
    let b: Vec<u8> = (0..t.len() / 2)
        .map(|i| u8::from_str_radix(&t[i * 2..i * 2 + 2], 16).unwrap())
        .collect();
    Some(String::from_utf8(b).unwrap())
}

fn dec_list(t: &str) -> Option<Vec<String>> {
    dec_token(t).map(|s| s.split(SEP1).map(str::to_string).collect())
}

fn dec_source(t: &str) -> Option<Source> {
    let s = dec_token(t)?;
    let p: Vec<&str> = s.split(SEP2).collect();
    Some(Source {
        kind: dec_token(p[0]),
        channels: p[1].parse().unwrap(),
        rate: p[2].parse().unwrap(),
        bits: p[3].parse().unwrap(),
        bitrate: p[4].parse().unwrap(),
        average: p[5].parse().unwrap(),
        objects: p[6].parse().unwrap(),
        header: p[7].parse().unwrap(),
    })
}

fn dec_pf(t: &str) -> Option<PlaybackFormat> {
    let s = dec_token(t)?;
    let p: Vec<&str> = s.split(SEP2).collect();
    Some(PlaybackFormat {
        kind: dec_token(p[0]),
        decoder: dec_token(p[1]),
        source: dec_source(p[2]),
        inferred: p[3].parse().unwrap(),
    })
}

fn dec_playing(t: &str) -> Playing {
    let s = dec_token(t).unwrap();
    let p: Vec<&str> = s.split(SEP2).collect();
    Playing {
        thread_type: p[0].parse().unwrap(),
        thread_rate: p[1].parse().unwrap(),
        hal_format: p[2].parse().unwrap(),
        hal_mask: p[3].parse().unwrap(),
        devices: p[4].parse().unwrap(),
        pid: p[5].parse().unwrap(),
        uid: p[6].parse().unwrap(),
        session: p[7].parse().unwrap(),
        id: p[8].parse().unwrap(),
        port: p[9].parse().unwrap(),
        format: p[10].parse().unwrap(),
        mask: p[11].parse().unwrap(),
        rate: p[12].parse().unwrap(),
        usage: p[13].parse().unwrap(),
        muted: p[14].parse().unwrap(),
        dap: p[15].parse().unwrap(),
    }
}

fn enc_text(t: &AudioText) -> String {
    format!(
        "{}{}{}{}{}",
        t.title,
        SEP2,
        t.summary,
        SEP2,
        t.lines.join(&SEP1.to_string())
    )
}

fn check_line(line: &str, counts: &mut HashMap<String, usize>) {
    // 每行格式：kind\targ1\t...\targN\texpected（中间参数可能包括空串编码 ""）
    let cols: Vec<&str> = line.split('\t').collect();
    let kind = cols[0];
    let a: Vec<&str> = cols[1..cols.len() - 1].to_vec();
    let e = cols[cols.len() - 1].to_string();
    *counts.entry(kind.to_string()).or_insert(0) += 1;
    let got = match kind {
        "codecKind" => dec_token(a[0])
            .and_then(|s| audio_names::codec_kind(Some(&s)))
            .map(|v| hex(v.as_bytes()))
            .unwrap_or_else(|| "-".to_string()),
        "mimeKind" => match audio_names::mime_kind(dec_token(a[0]).as_deref()) {
            Some(v) => hex(v.as_bytes()),
            None => "-".to_string(),
        },
        "lossless" => audio_names::lossless(dec_token(a[0]).as_deref()).to_string(),
        "compressed" => audio_names::compressed(a[0].parse().unwrap())
            .map(|v| hex(v.as_bytes()))
            .unwrap_or_else(|| "-".to_string()),
        "bits" => audio_names::bits(a[0].parse().unwrap())
            .map(|v| hex(v.as_bytes()))
            .unwrap_or_else(|| "-".to_string()),
        "rate" => audio_names::rate(a[0].parse().unwrap())
            .map(|v| hex(v.as_bytes()))
            .unwrap_or_else(|| "-".to_string()),
        "kbps" => audio_names::kbps(a[0].parse().unwrap())
            .map(|v| hex(v.as_bytes()))
            .unwrap_or_else(|| "-".to_string()),
        "channels" => audio_names::channels(a[0].parse().unwrap())
            .map(|v| hex(v.as_bytes()))
            .unwrap_or_else(|| "-".to_string()),
        "playingChannels" => Playing::channels(a[0].parse().unwrap()).to_string(),
        "device" => audio_names::device(a[0].parse().unwrap())
            .map(|d| format!("{}|{}", d.code, hex(d.label.as_bytes())))
            .unwrap_or_else(|| "-".to_string()),
        "bluetooth" => audio_names::bluetooth(a[0].parse().unwrap()).to_string(),
        "compat" => playback_format::compat(dec_token(a[0]).as_deref(), dec_token(a[1]).as_deref())
            .to_string(),
        "carries" => playback_format::carries(
            dec_token(a[0]).as_deref().unwrap_or(""),
            dec_token(a[1]).as_deref(),
        )
        .to_string(),
        "refine" => hex(playback_format::refine(
            dec_token(a[0]).unwrap().as_str(),
            dec_token(a[1]).as_deref(),
        )
        .as_bytes()),
        "concrete" => hex(playback_format::concrete(
            dec_token(a[0]).unwrap().as_str(),
            dec_token(a[1]).unwrap().as_str(),
        )
        .as_bytes()),
        "hint" => {
            let h = playback_format::hint(dec_source(a[0]).as_ref(), dec_source(a[1]).as_ref());
            match h {
                Some(s) => hex(format!(
                    "{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}",
                    s.kind
                        .as_deref()
                        .map(|k| hex(k.as_bytes()))
                        .unwrap_or_else(|| "-".into()),
                    SEP2,
                    s.channels,
                    SEP2,
                    s.rate,
                    SEP2,
                    s.bits,
                    SEP2,
                    s.bitrate,
                    SEP2,
                    s.average,
                    SEP2,
                    s.objects,
                    SEP2,
                    s.header
                )
                .as_bytes()),
                None => "-".to_string(),
            }
        }
        "asInferredIms" => {
            let f = dec_pf(a[0]).unwrap();
            let r = PlaybackFormat::as_inferred_ims(&f);
            hex(pf_payload(&r).as_bytes())
        }
        "byDecoder" => {
            let f = dec_pf(a[0]).unwrap();
            let r = PlaybackFormat::by_decoder(&f, &dec_token(a[1]).unwrap());
            hex(pf_payload(&r).as_bytes())
        }
        "matchCandidates" => {
            let bk_str = dec_token(a[0]).unwrap();
            let mut bk: ByKind = Vec::new();
            if bk_str != "-" {
                for entry in bk_str.split(SEP2) {
                    if let Some((k, names)) = entry.split_once('=') {
                        bk.push((
                            k.to_string(),
                            names.split(SEP1).map(str::to_string).collect(),
                        ));
                    }
                }
            }
            let r = playback_format::match_candidates(
                &bk,
                dec_token(a[1]).as_deref(),
                dec_source(a[2]).as_ref(),
            );
            match r {
                Some(f) => hex(pf_payload(&f).as_bytes()),
                None => "-".to_string(),
            }
        }
        "resolve" => {
            let r = playback_format::resolve(
                a[0].parse().unwrap(),
                dec_list(a[1]).as_deref(),
                dec_source(a[2]),
                dec_source(a[3]),
            );
            hex(pf_payload(&r).as_bytes())
        }
        "textOf" => {
            let t = audio_text::of(
                &dec_playing(a[0]),
                dec_token(a[1]).as_deref(),
                dec_source(a[2]),
                &dec_token(a[3]).unwrap(),
                dec_token(a[4]).as_deref(),
                dec_token(a[5]).as_deref(),
                a[6].parse().unwrap(),
                dec_token(a[7]).as_deref(),
            );
            hex(enc_text(&t).as_bytes())
        }
        "textOfProfile" => {
            let t = audio_text::of_with_profile(
                &dec_playing(a[0]),
                dec_token(a[1]).as_deref(),
                dec_source(a[2]),
                &dec_token(a[3]).unwrap(),
                dec_token(a[4]).as_deref(),
                dec_token(a[5]).as_deref(),
                a[6].parse().unwrap(),
                dec_token(a[7]).as_deref(),
                dec_token(a[8]).as_deref(),
            );
            hex(enc_text(&t).as_bytes())
        }
        "textOfFormat" => {
            let t = audio_text::of_format(
                &dec_playing(a[0]),
                dec_pf(a[1]).unwrap(),
                &dec_token(a[2]).unwrap(),
                dec_token(a[3]).as_deref(),
                dec_token(a[4]).as_deref(),
                a[5].parse().unwrap(),
                dec_token(a[6]).as_deref(),
                dec_token(a[7]).as_deref(),
            );
            hex(enc_text(&t).as_bytes())
        }
        "dumpParse" => {
            let got = audio_dump::parse(&dec_token(a[0]).unwrap_or_default());
            enc_playings(&got)
        }
        "key" => hex(audio_dump::key(&dec_playing(a[0])).as_bytes()),
        "mainPick" => match audio_dump::main(&dec_playings(a[0])) {
            Some(p) => playing_hex(p),
            None => "-".to_string(),
        },
        "playerExclusive" => {
            audio_dump::player_exclusive(dec_token(a[0]).as_deref(), a[1].parse().unwrap())
                .to_string()
        }
        "ac4SoleNoObjects" => {
            audio_dump::ac4_sole_no_objects(dec_token(a[0]).as_deref()).to_string()
        }
        "ac4DecoderKind" => audio_dump::ac4_decoder_kind(dec_token(a[0]).as_deref())
            .map(|s| hex(s.as_bytes()))
            .unwrap_or_else(|| "-".to_string()),
        "parseAc4Cfg" => audio_dump::parse_ac4_cfg(dec_token(a[0]).as_deref())
            .map(|c| format!("{},{},{}", c[0], c[1], c[2]))
            .unwrap_or_else(|| "-".to_string()),
        "parseHrirCfg" => audio_dump::parse_hrir_cfg(dec_token(a[0]).as_deref())
            .map(|c| format!("{},{}", c[0], c[1]))
            .unwrap_or_else(|| "-".to_string()),
        "codecClients" => {
            let cc = audio_dump::codec_clients(
                &dec_token(a[0]).unwrap_or_default(),
                a[1].parse().unwrap(),
            );
            enc_codec_clients(&cc)
        }
        "codecs" => {
            let names =
                audio_dump::codecs(&dec_token(a[0]).unwrap_or_default(), a[1].parse().unwrap());
            enc_list_hex(&names)
        }
        "extractors" => enc_extractors(&audio_dump::extractors(
            &dec_token(a[0]).unwrap_or_default(),
        )),
        "uniqueExtractor" => {
            let ex = audio_dump::extractors(&dec_token(a[0]).unwrap_or_default());
            audio_dump::unique_extractor(&ex, a[1].parse().unwrap())
                .map(|s| src_hex(&s))
                .unwrap_or_else(|| "-".to_string())
        }
        "systemHasActive" => audio_dump::system_has_active(&audio_dump::extractors(
            &dec_token(a[0]).unwrap_or_default(),
        ))
        .to_string(),
        "dumpBluetooth" => audio_dump::bluetooth(&dec_token(a[0]).unwrap_or_default())
            .map(|s| hex(s.as_bytes()))
            .unwrap_or_else(|| "-".to_string()),
        other => panic!("unknown fixture kind: {}", other),
    };
    assert_eq!(got, e, "kind={} args={:?}", kind, a);
}

fn pf_payload(f: &PlaybackFormat) -> String {
    format!(
        "{}{}{}{}{}{}{}",
        f.kind
            .as_deref()
            .map(|k| hex(k.as_bytes()))
            .unwrap_or_else(|| "-".into()),
        SEP2,
        f.decoder
            .as_deref()
            .map(|k| hex(k.as_bytes()))
            .unwrap_or_else(|| "-".into()),
        SEP2,
        match f.source.as_ref() {
            None => "-".to_string(),
            Some(s) => hex(format!(
                "{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}",
                s.kind
                    .as_deref()
                    .map(|k| hex(k.as_bytes()))
                    .unwrap_or_else(|| "-".into()),
                SEP2,
                s.channels,
                SEP2,
                s.rate,
                SEP2,
                s.bits,
                SEP2,
                s.bitrate,
                SEP2,
                s.average,
                SEP2,
                s.objects,
                SEP2,
                s.header
            )
            .as_bytes()),
        },
        SEP2,
        f.inferred
    )
}

fn hex(bytes: &[u8]) -> String {
    const H: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        s.push(H[(b >> 4) as usize] as char);
        s.push(H[(b & 15) as usize] as char);
    }
    s
}

#[test]
fn info_format_matches_java_golden_fixture() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/data/info_format_golden.tsv"
    );
    let text = std::fs::read_to_string(path).unwrap();
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut n = 0;
    for line in text.lines() {
        if line.is_empty() {
            continue;
        }
        check_line(line, &mut counts);
        n += 1;
    }
    assert!(n >= 3600, "fixture 行数偏少: {}", n);
    let mut keys: Vec<_> = counts.iter().collect();
    keys.sort();
    eprintln!("fixture total={} groups={:?}", n, keys);
    for required in [
        "codecKind",
        "mimeKind",
        "rate",
        "resolve",
        "textOf",
        "textOfProfile",
        "textOfFormat",
        "dumpParse",
        "codecClients",
        "extractors",
        "dumpBluetooth",
    ] {
        assert!(counts.contains_key(required), "missing group {}", required);
    }
}

#[test]
fn property_rate_half_up_matches_java_formatter() {
    for hz in [1, 10, 125, 1001, 2675, 44050, 96005, 48000, 44100] {
        let s = audio_names::rate(hz).unwrap();
        assert!(s.ends_with("kHz"));
        let body = &s[..s.len() - 3];
        assert!(!body.ends_with('0') || body == "0" || !body.contains('.'));
    }
    assert_eq!(audio_names::rate(44100).as_deref(), Some("44.1kHz"));
    assert_eq!(audio_names::rate(44050).as_deref(), Some("44.05kHz"));
    assert_eq!(audio_names::rate(96005).as_deref(), Some("96.01kHz"));
    // Java Formatter: Double.toString(2675/1000.0)="2.675" → HALF_UP → 2.68kHz
    assert_eq!(audio_names::rate(2675).as_deref(), Some("2.68kHz"));
}

#[test]
fn property_playing_channels_matches_audio_names_layout() {
    for mask in [0i64, 0x3, 0x3fff_ffff, 0x8000_0000_0000_0003u64 as i64, -1] {
        // AudioNames.channels 在低 30 位与 Playing::channels 同源
        let s = audio_names::channels(mask).unwrap_or_else(|| "0".to_string());
        let n: i32 = s.split('（').next().unwrap().parse().unwrap_or(0);
        assert_eq!(n, Playing::channels(mask));
    }
}

#[test]
fn property_pf_concrete_is_deterministic_and_java_ordered() {
    let kinds = [
        "PCM",
        "FLAC",
        "AC3",
        "E-AC3",
        "E-AC3 JOC",
        "AC3 / E-AC3",
        "AC4",
        "AC4 IMS",
        "AC4 A-JOC",
        "DTS",
        "DTS-HD",
    ];
    for a in kinds {
        for b in kinds {
            let ab = playback_format::concrete(a, b);
            // Java concrete(a,b) 精确顺序（PlaybackFormat.java:99-105）：
            // a==b→a；a=="AC3 / E-AC3"→b；b=="AC3 / E-AC3"→a；
            // a∈{"AC4","E-AC3","DTS"}→b；否则→a。
            let expected = if a == b {
                a
            } else if a == "AC3 / E-AC3" {
                b
            } else if b == "AC3 / E-AC3" {
                a
            } else if a == "AC4" || a == "E-AC3" || a == "DTS" {
                b
            } else {
                a
            };
            assert_eq!(ab, expected, "concrete({}, {}) (ab={})", a, b, ab);
            assert_eq!(playback_format::concrete(ab, ab), ab);
        }
    }
}

#[test]
fn property_hint_bitrate_and_average_follow_extracted() {
    let mut ex = Source {
        kind: Some("AC4".into()),
        bitrate: 768_000,
        average: true,
        ..Default::default()
    };
    let lo = Source {
        kind: Some("AC4".into()),
        bitrate: 500_000,
        average: false,
        ..Default::default()
    };
    let h = playback_format::hint(Some(&ex), Some(&lo)).unwrap();
    assert_eq!(h.bitrate, 768_000);
    assert!(h.average);
    ex.bitrate = 0;
    let h = playback_format::hint(Some(&ex), Some(&lo)).unwrap();
    assert_eq!(h.bitrate, 500_000);
    assert!(!h.average);
}

#[test]
fn property_match_candidates_respects_insertion_order() {
    let bk: ByKind = vec![
        (
            "AC4".into(),
            vec![
                "c2.dolby.ac4.decoder".into(),
                "c2.dolby.ac4.decoder.secure".into(),
            ],
        ),
        ("FLAC".into(), vec!["omx.google.flac.decoder".into()]),
    ];
    let r = playback_format::match_candidates(&bk, Some("AC4"), None).unwrap();
    assert_eq!(r.kind.as_deref(), Some("AC4"));
    assert_eq!(r.decoder.as_deref(), None); // 两家解码器 → null
    let bk2: ByKind = vec![("AC4".into(), vec!["c2.dolby.ac4.decoder".into()])];
    let r2 = playback_format::match_candidates(&bk2, Some("AC4"), None).unwrap();
    assert_eq!(r2.decoder.as_deref(), Some("c2.dolby.ac4.decoder"));
}

#[test]
fn property_audio_text_deterministic_and_lines_nonempty() {
    let p = Playing {
        thread_type: 4,
        thread_rate: 48000,
        hal_format: 5,
        hal_mask: 0x3,
        format: 0x2200_0000,
        mask: 0x3,
        rate: 48000,
        dap: true,
        ..Default::default()
    };
    let t1 = audio_text::of(&p, None, None, "手机扬声器", None, None, true, Some("App"));
    let t2 = audio_text::of(&p, None, None, "手机扬声器", None, None, true, Some("App"));
    assert_eq!(t1, t2);
    assert_eq!(
        t1,
        AudioText {
            title: t1.title.clone(),
            summary: t1.summary.clone(),
            lines: t1.lines.clone()
        }
    );
    assert!(!t1.title.is_empty());
    assert!(!t1.lines.is_empty());
}

fn playing_str(p: &Playing) -> String {
    let fields = [
        p.thread_type.to_string(),
        p.thread_rate.to_string(),
        p.hal_format.to_string(),
        p.hal_mask.to_string(),
        p.devices.to_string(),
        p.pid.to_string(),
        p.uid.to_string(),
        p.session.to_string(),
        p.id.to_string(),
        p.port.to_string(),
        p.format.to_string(),
        p.mask.to_string(),
        p.rate.to_string(),
        p.usage.to_string(),
        p.muted.to_string(),
        p.dap.to_string(),
    ];
    fields.join(&SEP2.to_string())
}

fn playing_hex(p: &Playing) -> String {
    hex(playing_str(p).as_bytes())
}

fn enc_playings(list: &[Playing]) -> String {
    if list.is_empty() {
        return "-".to_string();
    }
    let items: Vec<String> = list.iter().map(playing_hex).collect();
    hex(items.join(&SEP1.to_string()).as_bytes())
}

fn dec_playings(t: &str) -> Vec<Playing> {
    if t == "-" {
        return Vec::new();
    }
    let s = dec_token(t).unwrap_or_default();
    if s.is_empty() {
        return Vec::new();
    }
    s.split(SEP1).map(dec_playing).collect()
}

fn src_hex(s: &Source) -> String {
    let kind = s
        .kind
        .as_deref()
        .map(|k| hex(k.as_bytes()))
        .unwrap_or_else(|| "-".to_string());
    hex(format!(
        "{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}",
        kind,
        SEP2,
        s.channels,
        SEP2,
        s.rate,
        SEP2,
        s.bits,
        SEP2,
        s.bitrate,
        SEP2,
        s.average,
        SEP2,
        s.objects,
        SEP2,
        s.header
    )
    .as_bytes())
}

fn enc_list_hex(names: &[String]) -> String {
    hex(names.join(&SEP1.to_string()).as_bytes())
}

fn enc_codec_clients(cc: &CodecClients) -> String {
    hex(format!(
        "{}{}{}{}{}",
        enc_list_hex(&cc.names),
        SEP2,
        hex(cc.signature.as_bytes()),
        SEP2,
        cc.foreign_vendor_ac4
    )
    .as_bytes())
}

fn enc_extractors(ex: &Extractors) -> String {
    let entries: Vec<String> = ex
        .active
        .iter()
        .map(|(owner, list)| {
            let hs: Vec<String> = list.iter().map(src_hex).collect();
            format!("{}={}", owner, hs.join(","))
        })
        .collect();
    hex(format!("{}{}{}", ex.system, SEP2, entries.join(&SEP1.to_string())).as_bytes())
}

#[test]
fn property_parse_filters_types_3_6_and_inherits_thread_fields() {
    let track = "    7 yes 1234/ 10361 42 3 FMT 0x1 0a000001 00000003 48000 0 1 0 -inf\n";
    let mut dump = String::new();
    for (hexid, tt) in [("11", 0), ("22", 3), ("33", 6), ("44", 7)] {
        dump.push_str(&format!(
            "T thread 0x{hexid}, name p, tid 1, type {tt} (T)\n  Sample rate: 96000\n  HAL format: 0x5\n  Channel mask: 0x3\n  Output devices: 0x40\n"
        ));
        if tt == 7 {
            dump.push_str("  - name: DAP\n");
        }
        dump.push_str(track);
    }
    let out = audio_dump::parse(&dump);
    let types: Vec<i32> = out.iter().map(|p| p.thread_type).collect();
    assert_eq!(types, vec![0, 7]);
    for p in &out {
        assert_eq!(p.thread_rate, 96000);
        assert_eq!(p.hal_format, 5);
        assert_eq!(p.hal_mask, 3);
        assert_eq!(p.devices, 0x40);
        assert!(p.muted);
        assert_eq!(p.usage, 1);
        assert_eq!(audio_dump::channels(p.mask), 2);
        assert!(!audio_dump::key(p).is_empty());
    }
    assert_eq!(out[0].dap, false);
    assert_eq!(out[1].dap, true);

    // Local log 开启后直到下一个 thread 才恢复收轨
    let d2 = "T thread 0x11, name p, tid 1, type 0 (T)\n  Local log:\n".to_string() + track;
    assert!(audio_dump::parse(&d2).is_empty());
}

#[test]
fn property_main_media_priority_and_tie_first_wins() {
    let notify = Playing {
        port: 1,
        usage: 5,
        ..Default::default()
    };
    let media = Playing {
        port: 2,
        usage: 1,
        muted: false,
        ..Default::default()
    };
    let media_muted = Playing {
        port: 3,
        usage: 1,
        muted: true,
        ..Default::default()
    };
    let list = vec![notify.clone(), media.clone(), media_muted.clone()];
    assert_eq!(audio_dump::main(&list).unwrap().port, 2); // 同分取先出现者
    assert_eq!(
        audio_dump::main(&[media_muted.clone(), media.clone()])
            .unwrap()
            .port,
        2
    ); // 未静音 +16 胜出
    assert!(audio_dump::main(&[notify]).is_none());
    assert!(audio_dump::main(&[]).is_none());
}

#[test]
fn property_cfg_parsers_roundtrip_valid_and_reject_out_of_range() {
    for ims in 0..=1 {
        for tune in 0..=3 {
            for mc in 0..=1 {
                let s = format!("ac4cfg {ims} {tune} {mc} 99");
                assert_eq!(audio_dump::parse_ac4_cfg(Some(&s)), Some([ims, tune, mc]));
            }
        }
    }
    for want in 0..=3 {
        for now in 0..=3 {
            let s = format!("hrircfg {want} {now}");
            assert_eq!(audio_dump::parse_hrir_cfg(Some(&s)), Some([want, now]));
        }
    }
    assert_eq!(audio_dump::parse_ac4_cfg(Some("ac4cfg 2 0 0")), None);
    assert_eq!(audio_dump::parse_ac4_cfg(Some("ac4cfg 1 4 0")), None);
    assert_eq!(audio_dump::parse_hrir_cfg(Some("hrircfg 0 4")), None);
    assert_eq!(audio_dump::parse_ac4_cfg(None), None);
}

#[test]
fn property_codec_clients_signature_sorted_and_events_log_breaks() {
    let dump = "Pid: 10\n Id: 20\n Name: omx.google.aac.decoder\n Id: 5\n Name: c2.dolby.ac4.decoder\n \
                Pid: 99\n Id: 1\n Name: c2.dolby.ac4.decoder\nEvents logs\nPid: 10\n Name: omx.google.flac.decoder\n";
    let cc = audio_dump::codec_clients(dump, 10);
    assert_eq!(
        cc.names,
        vec![
            "omx.google.aac.decoder".to_string(),
            "c2.dolby.ac4.decoder".to_string()
        ]
    );
    let mut sorted = vec![
        "20:omx.google.aac.decoder".to_string(),
        "5:c2.dolby.ac4.decoder".to_string(),
    ];
    sorted.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    assert_eq!(cc.signature, sorted.join("|"));
    assert_eq!(cc.foreign_vendor_ac4, 1);
    assert_eq!(audio_dump::codecs(dump, 10), cc.names);
}

#[test]
fn property_extractors_unique_and_system_active_invariants() {
    let d = "mediaserver 7\nAExtractor for mime, pid 7: active\n\
             track { mime: (char*) audio/ac4 } : active\n\
             track { mime: (char*) audio/ac4 } : active\n\
             BExtractor for mime, pid 8: active\n\
             track { mime: (char*) audio/ac4 } : active\n";
    let ex = audio_dump::extractors(d);
    assert!(audio_dump::unique_extractor(&ex, 7).is_none()); // 两条不认
    assert!(audio_dump::unique_extractor(&ex, 8).is_some()); // 恰好一条才认
    assert!(audio_dump::unique_extractor(&ex, 404).is_none());
    assert!(audio_dump::system_has_active(&ex)); // system=7 有活跃音轨
    assert!(!audio_dump::system_has_active(&audio_dump::extractors(
        "mediaserver 99\n"
    )));
}
