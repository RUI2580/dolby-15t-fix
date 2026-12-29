//! `AudioNames.java` 纯逻辑迁移：编号/名字 → 叫法。零外部依赖。

use crate::java_math::{java_format_f64_2_half_up, java_trim};
use crate::playing::Playing;

/// Java `Object[]{int, String}` 的明确类型替代（代码 + 默认叫法）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceResult {
    pub code: i32,
    pub label: &'static str,
}

fn split_tokens(s: &str) -> Vec<&str> {
    s.split(|c: char| c == '.' || c == '_' || c == '-')
        .filter(|w| !w.is_empty())
        .collect()
}

/// 杜比解码器名字后面的 ".ac3" / ".eac3" / ".eac3-joc"（横线、下划线也行，尾巴 .secure 忽略）。
fn suffix_kind(rest: &str) -> Option<&'static str> {
    let tok: Vec<&str> = split_tokens(rest)
        .into_iter()
        .filter(|w| *w != "secure")
        .collect();
    let mut joc = false;
    let mut eac3 = false;
    let mut ac3 = false;
    for w in tok {
        if w == "joc" {
            joc = true;
        } else if w == "eac3" {
            eac3 = true;
        } else if w == "ac3" {
            ac3 = true;
        }
    }
    if eac3 {
        Some(if joc { "E-AC3 JOC" } else { "E-AC3" })
    } else if ac3 {
        Some("AC3")
    } else {
        None
    }
}

/// 解码器名字 → 格式名；不认识或不是音频返回 None。
pub fn codec_kind(name: Option<&str>) -> Option<&'static str> {
    let name = name?;
    let n = name.to_lowercase();
    if n.contains("encoder") {
        return None;
    }
    let dolby = "c2.dolby.eac3.decoder";
    if n.starts_with(dolby) {
        let rest = &n[dolby.len()..];
        if rest.is_empty() || rest == ".secure" {
            return Some("AC3 / E-AC3");
        }
        if !rest.starts_with('.') && !rest.starts_with('_') && !rest.starts_with('-') {
            return None;
        }
        return Some(suffix_kind(rest).unwrap_or("AC3 / E-AC3"));
    }
    let tok = split_tokens(&n);
    let joc = tok.contains(&"joc");
    for (i, w) in tok.iter().enumerate() {
        let res = match *w {
            "eac3" | "ec3" => Some(if joc || (i + 1 < tok.len() && tok[i + 1] == "joc") {
                "E-AC3 JOC"
            } else {
                "E-AC3"
            }),
            "ac4" => Some("AC4"),
            "ac3" => Some("AC3"),
            "flac" => Some("FLAC"),
            "alac" => Some("ALAC"),
            "aac" | "xaac" => Some("AAC"),
            "mp3" => Some("MP3"),
            "opus" => Some("Opus"),
            "vorbis" => Some("Vorbis"),
            "ape" => Some("APE"),
            "dsd" => Some("DSD"),
            "mpegh" => Some("MPEG-H"),
            "amr" | "amrnb" | "amrwb" => Some("AMR"),
            "wma" => Some("WMA"),
            "dts" => Some(if tok.contains(&"hd") { "DTS-HD" } else { "DTS" }),
            "iamf" => Some("IAMF"),
            "raw" => Some("PCM"),
            _ => None,
        };
        if res.is_some() {
            return res;
        }
    }
    None
}

/// 文件里的格式 → 格式名。
pub fn mime_kind(mime: Option<&str>) -> Option<String> {
    let mime = mime?;
    let lower = mime.to_lowercase();
    let mut m = java_trim(&lower);
    if let Some(semi) = m.find(';') {
        m = java_trim(&m[..semi]);
    }
    let res: Option<&str> = match m {
        "audio/ac4" | "audio/ac-4" => Some("AC4"),
        "audio/eac3" | "audio/e-ac-3" => Some("E-AC3"),
        "audio/eac3-joc" | "audio/e-ac-3-joc" => Some("E-AC3 JOC"),
        "audio/ac3" | "audio/ac-3" => Some("AC3"),
        "audio/flac" => Some("FLAC"),
        "audio/alac" => Some("ALAC"),
        "audio/aac" => Some("AAC"),
        "audio/mp4a-latm" => Some("AAC"),
        "audio/mpeg" => Some("MP3"),
        "audio/opus" => Some("Opus"),
        "audio/vorbis" => Some("Vorbis"),
        "audio/raw" => Some("PCM"),
        "audio/x-wav" | "audio/wav" | "audio/vnd.wave" => Some("PCM"),
        "audio/x-flac" => Some("FLAC"),
        "audio/vnd.dts" => Some("DTS"),
        "audio/vnd.dts.hd" => Some("DTS-HD"),
        "audio/true-hd" | "audio/truehd" | "audio/mlp" => Some("TrueHD"),
        "audio/x-ape" | "audio/ape" => Some("APE"),
        "audio/x-ms-wma" => Some("WMA"),
        "audio/amr-wb" | "audio/3gpp" => Some("AMR"),
        "audio/mp4" => None,
        _ => {
            if !m.starts_with("audio/") {
                None
            } else {
                match codec_kind(Some(&m[6..])) {
                    Some(k) => Some(k),
                    None => Some(""),
                }
            }
        }
    };
    res.map(|k| {
        if k.is_empty() {
            m[6..].to_uppercase()
        } else {
            k.to_string()
        }
    })
}

pub fn lossless(kind: Option<&str>) -> bool {
    matches!(
        kind,
        Some("FLAC" | "ALAC" | "PCM" | "APE" | "DSD" | "TrueHD")
    )
}

/// 音频服务里压缩格式的编号 → 格式名；PCM 返回 None。
pub fn compressed(format: i32) -> Option<&'static str> {
    if format == 0x0a00_0001 {
        return Some("E-AC3 JOC");
    }
    match (format as u32) >> 24 {
        0x00 => None,
        0x01 => Some("MP3"),
        0x02 | 0x03 | 0x17 => Some("AMR"),
        0x04 | 0x05 | 0x06 | 0x14 | 0x1E | 0x25 => Some("AAC"),
        0x07 => Some("Vorbis"),
        0x08 => Some("Opus"),
        0x09 => Some("AC3"),
        0x0A => Some("E-AC3"),
        0x0B => Some("DTS"),
        0x0C => Some("DTS-HD"),
        0x0D => Some("IEC61937"),
        0x0E => Some("TrueHD"),
        0x24 => Some("MAT"),
        0x15 => Some("WMA"),
        0x16 => Some("WMA Pro"),
        0x18 => Some("MP2"),
        0x1A => Some("DSD"),
        0x1B => Some("FLAC"),
        0x1C => Some("ALAC"),
        0x1D => Some("APE"),
        0x22 => Some("AC4"),
        0x2C => Some("MPEG-H"),
        _ => Some("压缩格式"),
    }
}

/// PCM 格式编号 → 位深叫法。
pub fn bits(format: i32) -> Option<&'static str> {
    match format {
        1 => Some("16bit"),
        2 => Some("8bit"),
        3 => Some("32bit"),
        4 => Some("24bit"),
        5 => Some("32位浮点"),
        6 => Some("24bit"),
        _ => None,
    }
}

pub fn rate(hz: i32) -> Option<String> {
    if hz <= 0 {
        return None;
    }
    if hz % 1000 == 0 {
        return Some(format!("{}kHz", hz / 1000));
    }
    let mut s = java_format_f64_2_half_up(hz as f64 / 1000.0);
    while s.ends_with('0') {
        s.pop();
    }
    if s.ends_with('.') {
        s.pop();
    }
    Some(format!("{}kHz", s))
}

pub fn kbps(bps: i64) -> Option<String> {
    if bps <= 0 {
        return None;
    }
    Some(format!("{} kbps", (bps + 500) / 1000))
}

/// 声道 → “12（7.1.4）”这种写法。
pub fn channels(mask: i64) -> Option<String> {
    let n = Playing::channels(mask);
    if n == 0 {
        return None;
    }
    let mut layout: Option<String> = None;
    if (((mask as u64) >> 30) & 3) == 0 {
        let m = (mask as u64) & 0x3fff_ffff;
        let lfe = (m & 0x8000_08).count_ones() as i32;
        let top = (m & 0x000f_f800).count_ones() as i32;
        let main = n - lfe - top;
        if n > 1 {
            layout = Some(format!(
                "{}.{}{}",
                main,
                lfe,
                if top > 0 {
                    format!(".{}", top)
                } else {
                    String::new()
                }
            ));
        }
    }
    if n == 1 {
        return Some("1（单声道）".to_string());
    }
    if n == 2 && layout.as_deref() == Some("2.0") {
        return Some("2（立体声）".to_string());
    }
    Some(match layout {
        Some(l) => format!("{}（{}）", n, l),
        None => n.to_string(),
    })
}

/// 音频服务的输出设备编号 → {安卓设备类型, 默认叫法}；不认识返回 None。
pub fn device(d: i64) -> Option<DeviceResult> {
    let r = |code, label| Some(DeviceResult { code, label });
    match d {
        0x1 => r(1, "听筒"),
        0x2 => r(2, "手机扬声器"),
        0x4 => r(3, "有线耳机"),
        0x8 => r(4, "有线耳机"),
        0x10 | 0x20 | 0x40 => r(7, "蓝牙通话"),
        0x80 | 0x100 => r(8, "蓝牙耳机"),
        0x200 => r(8, "蓝牙音箱"),
        0x400 => r(9, "HDMI"),
        0x2000 => r(12, "USB 配件"),
        0x4000 => r(11, "USB 设备"),
        0x400_0000 => r(22, "USB 耳机"),
        0x2000_0000 => r(26, "蓝牙耳机（LE）"),
        0x2000_0001 => r(27, "蓝牙音箱（LE）"),
        0x2000_0002 => r(30, "蓝牙广播"),
        0x800_0000 => r(23, "助听器"),
        _ => None,
    }
}

pub fn bluetooth(d: i64) -> bool {
    d == 0x80 || d == 0x100 || d == 0x200 || (d & 0x2000_0000) != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codec_kind_cases() {
        assert_eq!(codec_kind(None), None);
        assert_eq!(
            codec_kind(Some("C2.Dolby.EAC3.Decoder")),
            Some("AC3 / E-AC3")
        );
        assert_eq!(codec_kind(Some("c2.dolby.eac3.decoder.ac3")), Some("AC3"));
        assert_eq!(
            codec_kind(Some("c2.dolby.eac3.decoder.eac3-joc.secure")),
            Some("E-AC3 JOC")
        );
        assert_eq!(codec_kind(Some("omx.google.eac3.decoder")), Some("E-AC3"));
        assert_eq!(codec_kind(Some("c2.dolby.eac3.encoder")), None);
        assert_eq!(
            codec_kind(Some("c2.dolby.eac3.decoder_extra")),
            Some("AC3 / E-AC3")
        );
        assert_eq!(codec_kind(Some("unknown.decoder")), None);
        assert_eq!(codec_kind(Some("dts.hd.decoder")), Some("DTS-HD"));
    }

    #[test]
    fn mime_kind_cases() {
        assert_eq!(mime_kind(None), None);
        assert_eq!(
            mime_kind(Some(" AUDIO/AC4 ; codecs=x ")).as_deref(),
            Some("AC4")
        );
        assert_eq!(mime_kind(Some("audio/mp4")).as_deref(), None);
        assert_eq!(mime_kind(Some("audio/x-weird")).as_deref(), Some("X-WEIRD"));
        assert_eq!(mime_kind(Some("video/mp4")).as_deref(), None);
    }

    #[test]
    fn compressed_and_bits_boundaries() {
        assert_eq!(compressed(0x0a00_0001), Some("E-AC3 JOC"));
        assert_eq!(compressed(0x0000_0001), None);
        assert_eq!(compressed(0x2200_0000), Some("AC4"));
        assert_eq!(compressed(-16_777_216), Some("压缩格式"));
        assert_eq!(bits(1), Some("16bit"));
        assert_eq!(bits(5), Some("32位浮点"));
        assert_eq!(bits(99), None);
    }

    #[test]
    fn rate_kbps_channels_device() {
        assert_eq!(rate(0), None);
        assert_eq!(rate(48000).as_deref(), Some("48kHz"));
        assert_eq!(rate(44100).as_deref(), Some("44.1kHz"));
        assert_eq!(kbps(0), None);
        assert_eq!(kbps(192_500).as_deref(), Some("193 kbps"));
        assert_eq!(channels(0), None);
        assert_eq!(channels(0x3).as_deref(), Some("2（立体声）"));
        assert_eq!(
            device(0x2),
            Some(DeviceResult {
                code: 2,
                label: "手机扬声器"
            })
        );
        assert_eq!(device(0x3), None);
        assert!(bluetooth(0x80));
        assert!(!bluetooth(0x2));
    }
}
