//! `AudioText.java` 纯逻辑迁移：把查到的信息排成通知文字。零外部依赖。

use crate::audio_names;
use crate::playback_format::{self, PlaybackFormat};
use crate::playing::Playing;

/// Java `AudioText.Source`：正在放的文件本身的信息。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Source {
    pub kind: Option<String>,
    pub channels: i32,
    pub rate: i32,
    pub bits: i32,
    pub bitrate: i64,
    /// 码率是用文件大小除以时长算的
    pub average: bool,
    /// AC4 A-JOC 还原出的对象数（dac4 里写的）
    pub objects: i32,
    /// 这份信息是从文件头里读出来的
    pub header: bool,
}

/// Java `AudioText`：标题、摘要与逐行文字。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AudioText {
    pub title: String,
    pub summary: String,
    pub lines: Vec<String>,
}

fn join(items: &[String], sep: &str) -> String {
    let mut b = String::new();
    for s in items {
        if !b.is_empty() {
            b.push_str(sep);
        }
        b.push_str(s);
    }
    b
}

/// Java `of(p, codec, src, device, bt, spat, dolbyOn, app)`。
#[allow(clippy::too_many_arguments)]
pub fn of(
    p: &Playing,
    codec: Option<&str>,
    src: Option<Source>,
    device: &str,
    bt: Option<&str>,
    spat: Option<&str>,
    dolby_on: bool,
    app: Option<&str>,
) -> AudioText {
    of_with_profile(p, codec, src, device, bt, spat, dolby_on, app, None)
}

/// Java `of(p, codec, src, device, bt, spat, dolbyOn, app, profile)`。
#[allow(clippy::too_many_arguments)]
pub fn of_with_profile(
    p: &Playing,
    codec: Option<&str>,
    src: Option<Source>,
    device: &str,
    bt: Option<&str>,
    spat: Option<&str>,
    dolby_on: bool,
    app: Option<&str>,
    profile: Option<&str>,
) -> AudioText {
    let fmt = playback_format::resolve_single(p.format, codec, src, None);
    of_format(p, fmt, device, bt, spat, dolby_on, app, profile)
}

/// Java `of(p, PlaybackFormat fmt, device, bt, spat, dolbyOn, app, profile)`。
#[allow(clippy::too_many_arguments)]
pub fn of_format(
    p: &Playing,
    fmt: PlaybackFormat,
    device: &str,
    bt: Option<&str>,
    spat: Option<&str>,
    dolby_on: bool,
    app: Option<&str>,
    profile: Option<&str>,
) -> AudioText {
    let mut t = AudioText::default();
    let kind = fmt.kind.clone();
    let src = fmt.source.clone();

    let by: Option<String> = if let Some(dec) = fmt.decoder.as_deref() {
        Some(
            if dec.to_lowercase().contains("dolby") {
                "杜比解码器"
            } else {
                "系统解码器"
            }
            .to_string(),
        )
    } else if audio_names::compressed(p.format).is_some() {
        Some(
            if p.thread_type == 4 {
                "硬件解码"
            } else {
                "直通，不在手机上解码"
            }
            .to_string(),
        )
    } else if kind.is_some() {
        Some("解码器未知".to_string())
    } else {
        None
    };
    let ch = audio_names::channels(p.mask);
    let ch_n = Playing::channels(p.mask);

    // 标题：格式 · 声道 · 采样率
    let mut head: Vec<String> = Vec::new();
    head.push(fmt.label());
    if ch_n > 0 {
        head.push(format!("{} 声道", ch_n));
    }
    let hz = audio_names::rate(
        src.as_ref()
            .filter(|s| s.rate > 0)
            .map(|s| s.rate)
            .unwrap_or(p.rate),
    );
    let bits_known =
        src.as_ref().map_or(false, |s| s.bits > 0) && audio_names::lossless(kind.as_deref());
    if let (Some(s), Some(h)) = (src.as_ref(), hz.as_ref()) {
        if bits_known {
            head.push(format!("{}bit/{}", s.bits, h));
        }
    }
    if !bits_known {
        if let Some(h) = hz.as_ref() {
            head.push(h.clone());
        }
    }
    t.title = join(&head, " · ");

    t.lines.push(format!(
        "设备：{}{}",
        device,
        bt.map(|b| format!("（{}）", b)).unwrap_or_default()
    ));
    let decoder_line = match (kind.as_deref(), by.as_deref()) {
        (Some(k), Some(b)) => format!("{}（{}{}）", k, b, if fmt.inferred { "，推断" } else { "" }),
        (_, Some(b)) => b.to_string(),
        _ => "原始编码未知".to_string(),
    };
    t.lines.push(format!("解码器：{}", decoder_line));

    let mut c = String::from("声道：");
    let objs = src.as_ref().map_or(false, |s| {
        s.objects > 0 && kind.as_deref() == Some("AC4 A-JOC")
    });
    let ims_up = kind.as_deref() == Some("AC4 IMS") && ch_n > 2;
    if objs {
        c.push_str(&format!("{} 对象 → ", src.as_ref().unwrap().objects));
    } else if ims_up {
        c.push_str("2 → ");
    } else if let Some(s) = src.as_ref() {
        if s.channels > 0
            && s.channels != ch_n
            && (kind.is_none() || !kind.as_ref().unwrap().starts_with("AC4"))
        {
            c.push_str(&format!("{} → ", s.channels));
        }
    }
    if (objs || ims_up)
        && ch.as_deref().map_or(false, |x| {
            x.find('（').unwrap_or(0) > 0 && x.ends_with('）')
        })
    {
        let s = ch.as_deref().unwrap();
        let idx = s.find('（').unwrap();
        c.push_str(&s[idx + '（'.len_utf8()..s.len() - '）'.len_utf8()]);
    } else {
        c.push_str(ch.as_deref().unwrap_or("未知"));
    }
    let out = Playing::channels(p.hal_mask);
    let spatial = p.thread_type == 7 && (ch_n > 2 || spat == Some("2") || spat == Some("3"));
    if spatial {
        c.push_str(&format!(" → 空间音频 → {}", if out > 0 { out } else { 2 }));
    } else if out > 0 && ch_n > out {
        c.push_str(&format!(" → 混成 {}", out));
    }
    t.lines.push(c);

    let mut br = src.as_ref().and_then(|s| audio_names::kbps(s.bitrate));
    if let (Some(b), Some(s)) = (br.as_mut(), src.as_ref()) {
        if s.average {
            *b = format!("约 {}", b);
        }
    }
    t.lines.push(format!(
        "码率：{}",
        match br.as_deref() {
            Some(b) => b.to_string(),
            None if src.is_none() => "读不到（多为在线播放）".to_string(),
            None => "文件里没有写".to_string(),
        }
    ));

    let mut b = String::from("位深：");
    let fb = if bits_known {
        src.as_ref().map(|s| format!("{}bit", s.bits))
    } else {
        None
    };
    let tb = audio_names::bits(p.format);
    let ob = audio_names::bits(p.hal_format);
    let mut bl: Vec<String> = Vec::new();
    if let Some(f) = fb.as_deref() {
        bl.push(f.to_string());
    }
    if let Some(t) = tb {
        if fb.as_deref() != Some(t) && Some(t) != ob {
            bl.push(match fb.as_deref() {
                None => format!("播放 {}", t),
                Some(_) => t.to_string(),
            });
        }
    }
    if let Some(o) = ob {
        bl.push(format!("输出 {}", o));
    } else if let (Some(t), Some(f)) = (tb, fb.as_deref()) {
        if t == f {
            bl.push(format!("播放 {}", t));
        }
    }
    let bits_text = if bl.is_empty() {
        "未知".to_string()
    } else {
        join(&bl, " → ")
    };
    b.push_str(&bits_text);
    t.lines.push(b);

    let mut r = String::from("采样率：");
    let three = src
        .as_ref()
        .map_or(false, |s| s.rate > 0 && s.rate != p.rate);
    if three {
        let sr = src.as_ref().unwrap().rate;
        r.push_str(&audio_names::rate(sr).unwrap_or_default());
        r.push_str(" → ");
    }
    r.push_str(
        &(if p.rate > 0 {
            audio_names::rate(p.rate)
        } else {
            None
        })
        .unwrap_or_else(|| "未知".to_string()),
    );
    if p.thread_rate > 0 && p.thread_rate != p.rate {
        let tr = audio_names::rate(p.thread_rate).unwrap_or_default();
        r.push_str(if three { " → " } else { " → 输出 " });
        r.push_str(&tr);
        if !three {
            r.push_str("（被转换）");
        }
    }
    t.lines.push(r);

    let sp = if spatial {
        Some("处理中")
    } else if p.thread_type == 7 || spat == Some("1") {
        Some("未处理")
    } else {
        None
    };
    let path = match p.thread_type {
        1 => Some("直通"),
        4 => Some("硬件解码"),
        5 => Some("低延迟"),
        8 => Some("比特直出"),
        _ => None,
    };
    let mut fx: Vec<String> = Vec::new();
    fx.push(if !dolby_on {
        "杜比关".to_string()
    } else if p.dap {
        match profile {
            Some(pr) => format!("杜比开（{}）", pr),
            None => "杜比开".to_string(),
        }
    } else {
        "杜比未作用".to_string()
    });
    if let Some(s) = sp {
        if path.is_none() {
            fx.push(format!("空间音频{}", s));
        }
    }
    if let Some(pa) = path {
        fx.push(pa.to_string());
    }
    t.lines.push(format!("处理：{}", join(&fx, " · ")));
    if let Some(a) = app {
        t.lines.push(format!("应用：{}", a));
    }

    let mut s: Vec<String> = Vec::new();
    s.push(device.to_string());
    if let Some(b) = br.as_deref() {
        s.push(b.to_string());
    }
    let last_bits = ob.or(tb);
    if let Some(lb) = last_bits {
        s.push(format!("输出 {}", lb));
    }
    if spatial {
        s.push("空间音频".to_string());
    }
    t.summary = join(&s, " · ");
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_playing() -> Playing {
        Playing {
            thread_type: 4,
            thread_rate: 48000,
            hal_format: 5,
            hal_mask: 0x3,
            devices: 0x2,
            format: 0x2200_0000,
            mask: 0x3,
            rate: 48000,
            dap: true,
            ..Playing::default()
        }
    }

    #[test]
    fn of_simple_contains_expected_lines() {
        let t = of(
            &sample_playing(),
            None,
            None,
            "手机扬声器",
            None,
            None,
            true,
            Some("MXPlayer"),
        );
        assert_eq!(t.title, "AC4 · 2 声道 · 48kHz");
        assert_eq!(t.lines[0], "设备：手机扬声器");
        assert_eq!(t.lines[1], "解码器：AC4（硬件解码）");
        assert_eq!(t.lines[3], "码率：读不到（多为在线播放）");
        assert_eq!(t.lines.last().unwrap(), "应用：MXPlayer");
        assert_eq!(t.summary, "手机扬声器 · 输出 32位浮点");
    }

    #[test]
    fn of_with_source_and_fullwidth_parens() {
        let mut p = sample_playing();
        p.mask = 0x3fff_ffff;
        p.thread_type = 7;
        let src = Source {
            kind: Some("AC4 A-JOC".to_string()),
            channels: 2,
            rate: 48000,
            bits: 24,
            bitrate: 768_000,
            average: true,
            objects: 16,
            header: true,
        };
        let t = of_with_profile(
            &p,
            None,
            Some(src),
            "HDMI",
            Some("杜比全景声"),
            Some("2"),
            false,
            None,
            Some("电影"),
        );
        // AC4 A-JOC 非无损，标题不带 bit 深度
        assert!(!t.title.contains("24bit"));
        assert!(
            t.lines
                .iter()
                .any(|l| l.contains("16 对象 → 7.1.4") || l.contains("16 对象 → "))
        );
        assert!(t.lines.iter().any(|l| l.contains("杜比关")));
        assert!(t.summary.contains("空间音频"));
    }

    #[test]
    fn join_handles_empty_elements() {
        assert_eq!(join(&["".to_string(), "b".to_string()], " · "), "b");
        assert_eq!(join(&["a".to_string(), "b".to_string()], " · "), "a · b");
    }
}
