//! 与 `tools/gen_headtrack_logic_fixture.java` 生成的 Java 黄金 fixture 逐位对拍。
//! 覆盖 ChannelLayout 与 SpatialStatus 的全部公开方法、边界值、随机掩码与 dumpsys 文本。

use dolby_app::channel_layout::{
    BIT_FL, Speaker, TIER_BED, face_pitch_deg, face_yaw_deg, from_mask, layout_label, lockable,
    reference_7_1_4_speakers, tier_counts,
};
use dolby_app::spatial_status::SpatialStatus;

const GOLDEN: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/data/headtrack_logic_golden.tsv"
);

fn bits(v: f32) -> String {
    format!("{:08x}", v.to_bits())
}

fn hex(v: u64) -> String {
    format!("{:016x}", v)
}

fn speaker_line(s: &Speaker) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        hex(s.bit),
        s.code,
        s.zh_name,
        s.en_name,
        bits(s.azimuth_deg),
        bits(s.elevation_deg),
        s.tier,
        bits(s.ux),
        bits(s.uy),
        bits(s.uz),
        s.active
    )
}

fn speakers_lines(list: &[Speaker]) -> String {
    list.iter().map(speaker_line).collect::<Vec<_>>().join(";")
}

fn status_line(s: &SpatialStatus) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        s.spatial_enabled,
        s.head_tracking_supported,
        s.head_tracking_enabled,
        s.head_tracking_active,
        s.active_tracks,
        s.head_sensor_handle,
        s.desired_mode,
        s.actual_mode,
        s.auto_recenter_window_ms,
        bits(s.auto_recenter_threshold_rad),
        b64_encode(s.last_recenter_event.as_bytes())
    )
}

fn b64_encode(data: &[u8]) -> String {
    const TAB: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let n = (chunk[0] as u32) << 16
            | (chunk.get(1).copied().unwrap_or(0) as u32) << 8
            | chunk.get(2).copied().unwrap_or(0) as u32;
        out.push(TAB[((n >> 18) & 63) as usize] as char);
        out.push(TAB[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TAB[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TAB[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn b64_decode(s: &str) -> String {
    let mut acc: u32 = 0;
    let mut nbits = 0;
    let mut out = Vec::new();
    for b in s.bytes() {
        if b == b'=' {
            break;
        }
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => panic!("bad base64 char {b}"),
        } as u32;
        acc = (acc << 6) | v;
        nbits += 6;
        if nbits >= 8 {
            nbits -= 8;
            out.push(((acc >> nbits) & 0xff) as u8);
        }
    }
    String::from_utf8(out).expect("base64 dump must be valid UTF-8")
}

#[test]
fn channel_layout_and_spatial_status_match_java_golden() {
    let body = std::fs::read_to_string(GOLDEN).expect("read golden fixture");
    let mut total = 0usize;
    let mut first_diff: Option<String> = None;
    for (idx, line) in body.lines().enumerate() {
        if line.is_empty() {
            continue;
        }
        let mut it = line.splitn(3, '\t');
        let method = it.next().unwrap();
        let input = it.next().unwrap();
        let expected = it.next().unwrap();
        total += 1;
        let actual = match method {
            "fromMask" => {
                let mask = u64::from_str_radix(input, 16).unwrap();
                speakers_lines(&from_mask(mask))
            }
            "layoutLabel" => {
                let mask = u64::from_str_radix(input, 16).unwrap();
                layout_label(mask)
            }
            "tierCounts" => {
                let mask = u64::from_str_radix(input, 16).unwrap();
                let c = tier_counts(mask);
                format!("{},{},{}", c[0], c[1], c[2])
            }
            "reference" => speakers_lines(&reference_7_1_4_speakers()),
            "withActive" => {
                let on = input == "true";
                let s = reference_7_1_4_speakers()[if on { 11 } else { 0 }].with_active(on);
                speakers_lines(&[s])
            }
            "lockable" => {
                let bit = u64::from_str_radix(input, 16).unwrap();
                let s = reference_7_1_4_speakers()
                    .into_iter()
                    .find(|x| x.bit == bit);
                lockable(s.as_ref()).to_string()
            }
            "faceYawDeg" => {
                let az = f32::from_bits(u32::from_str_radix(input, 16).unwrap());
                let s = Speaker::new(BIT_FL, "L", "左前", "Front Left", az, 0.0, TIER_BED, true);
                bits(face_yaw_deg(&s))
            }
            "facePitchDeg" => {
                let el = f32::from_bits(u32::from_str_radix(input, 16).unwrap());
                let s = Speaker::new(BIT_FL, "L", "左前", "Front Left", 0.0, el, TIER_BED, true);
                bits(face_pitch_deg(&s))
            }
            "statusParse" => status_line(&SpatialStatus::parse(Some(&b64_decode(input)))),
            "shouldShowDock" => SpatialStatus::parse(Some(&b64_decode(input)))
                .should_show_dock()
                .to_string(),
            other => panic!("unknown fixture method {other} at line {}", idx + 1),
        };
        if actual != expected && first_diff.is_none() {
            first_diff = Some(format!(
                "line {} {method} in={input}\n  expected={expected}\n  actual  ={actual}",
                idx + 1
            ));
        }
    }
    assert!(total >= 1000, "too few golden cases: {total}");
    if let Some(diff) = first_diff {
        panic!("{diff}");
    }
    println!("headtrack_logic_parity: {total} golden cases matched bit-exact");
}
