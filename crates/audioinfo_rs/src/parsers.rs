//! Pure text parsers and the AC4 thread state machine ported from `audioinfo.c`.

use crate::platform::{
    Config, Platform, c_atoi, c_atoi64, parse_hex_prefix, parse_hrircfg,
    parse_two_ints_after_two_words,
};

pub fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    hay.windows(needle.len()).position(|w| w == needle)
}

fn lines(b: &[u8]) -> impl Iterator<Item = &[u8]> {
    b.split(|&c| c == b'\n')
}

pub fn codecs(b: &[u8]) -> Vec<u8> {
    match find(b, b"Events logs") {
        Some(i) => b[..i].to_vec(),
        None => b.to_vec(),
    }
}

pub fn extractor(b: &[u8], media_pid: i32) -> Vec<u8> {
    let mut out = format!("mediaserver {media_pid}\n").into_bytes();
    let Some(start) = find(b, b"Recent extractors") else {
        return out;
    };
    let mut p = start;
    for _ in 0..60 {
        if p >= b.len() {
            break;
        }
        let e = find(&b[p..], b"\n").map(|x| p + x).unwrap_or(b.len());
        let line = &b[p..e];
        let from = find(line, b", source ");
        let mut to = find(line, b", pid ");
        if let Some(t) = to {
            let mut q = t + 1;
            while let Some(rel) = find(&line[q..], b", pid ") {
                to = Some(q + rel);
                q = to.unwrap() + 1;
            }
        }
        if let (Some(f), Some(t)) = (from, to) {
            if f < t {
                out.extend_from_slice(&line[..f]);
                out.extend_from_slice(&line[t..]);
            }
        } else if find(line, b"track {").is_some() {
            out.extend_from_slice(line);
        }
        out.push(b'\n');
        p = if e < b.len() { e + 1 } else { b.len() };
    }
    out
}

pub fn player(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut p = 0;
    while let Some(rel) = find(&b[p..], b"AttributionSource(") {
        p += rel;
        let e = find(&b[p..], b"\n").map(|x| p + x).unwrap_or(b.len());
        if let Some(q) = find(&b[p..e], b"{pid: ") {
            let pid = c_atoi(&String::from_utf8_lossy(&b[p + q + 6..e]));
            if pid > 0 {
                out.extend_from_slice(format!("{pid}\n").as_bytes());
            }
        }
        p = if e < b.len() { e + 1 } else { b.len() };
    }
    out
}

pub fn bluetooth(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for line in lines(b) {
        if let Some(m) = find(line, b"mCodecConfig:") {
            out.extend_from_slice(&line[m..]);
            out.push(b'\n');
        }
    }
    out
}

pub fn spatial(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let Some(mut p) = find(b, b"Spatializer:") else {
        return out;
    };
    for _ in 0..24 {
        if p >= b.len() {
            break;
        }
        let e = find(&b[p..], b"\n").map(|x| p + x).unwrap_or(b.len());
        let line = &b[p..e];
        if find(line, b"CommandLog").is_some() || find(line, b"SpatializerPoseController").is_some()
        {
            p = if e < b.len() { e + 1 } else { b.len() };
            break;
        }
        out.extend_from_slice(line);
        out.push(b'\n');
        p = if e < b.len() { e + 1 } else { b.len() };
    }
    let mut last_recenter = String::new();
    let mut in_recenter = false;
    while p < b.len() {
        let e = find(&b[p..], b"\n").map(|x| p + x).unwrap_or(b.len());
        let line = String::from_utf8_lossy(&b[p..e]).into_owned();
        if line.contains("IAudioPolicyService") {
            break;
        }
        if line.contains("autoRecenterWindowDuration:")
            || line.contains("autoRecenterRotationalThreshold:")
        {
            out.extend_from_slice(line.as_bytes());
            out.push(b'\n');
        } else if line.contains("ReCenterHistory:") {
            in_recenter = true;
        } else if in_recenter {
            if line.contains("SensorPoseProvider:") || line.contains("Pose (") {
                in_recenter = false;
            } else if line.contains("recenter Head") {
                last_recenter = line.trim_start_matches([' ', '\t']).to_string();
                last_recenter.truncate(191);
            }
        }
        p = if e < b.len() { e + 1 } else { b.len() };
    }
    if !last_recenter.is_empty() {
        out.extend_from_slice(b"LastRecenterHead: ");
        out.extend_from_slice(last_recenter.as_bytes());
        out.push(b'\n');
    }
    out
}

pub fn headpose(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let Some(ht) = find(b, b"android.sensor.head_tracker(37)") else {
        return out;
    };
    let ls = b[..ht]
        .iter()
        .rposition(|&c| c == b'\n')
        .map(|x| x + 1)
        .unwrap_or(0);
    let line = &b[ls..];
    let Some(rp) = find(line, b")") else {
        return out;
    };
    let Some(bar) = find(line, b"|") else {
        return out;
    };
    if rp >= bar {
        return out;
    }
    let mut name = String::from_utf8_lossy(&line[rp + 1..bar])
        .trim_matches([' ', '\t'])
        .to_string();
    if name.len() >= 128 {
        name.truncate(127);
    }
    if name.is_empty() {
        return out;
    }
    out.extend_from_slice(format!("name={name}\n").as_bytes());

    let hdr = format!("{name}: last ");
    let Some(sec) = find(b, hdr.as_bytes()) else {
        return out;
    };
    let mut p = find(&b[sec..], b"\n")
        .map(|x| sec + x + 1)
        .unwrap_or(b.len());
    let mut last: Option<&[u8]> = None;
    for _ in 0..24 {
        if p >= b.len() {
            break;
        }
        p += 1;
        if p >= b.len() || (b[p] != b' ' && b[p] != b'\t') {
            break;
        }
        let e = find(&b[p..], b"\n").map(|x| p + x).unwrap_or(b.len());
        let l = &b[p..e];
        if find(l, b"ts=").is_some() && find(l, b")").is_some() {
            last = Some(l);
        }
        p = e;
    }
    let Some(last) = last else {
        return out;
    };
    let s = String::from_utf8_lossy(last);
    let tsv = find(last, b"ts=")
        .and_then(|i| {
            s[i + 3..]
                .split(|c: char| !c.is_ascii_digit() && c != '.' && c != '-' && c != '+')
                .next()
        })
        .and_then(|t| t.parse::<f64>().ok())
        .unwrap_or(0.0);
    let Some(rp) = find(last, b")") else {
        return out;
    };
    let rest = s[rp + 1..].trim_start();
    let mut vals = [0.0f32; 6];
    let mut got = 0;
    for (i, tok) in rest.split(',').enumerate() {
        if i >= 6 {
            break;
        }
        let t = tok.trim();
        let end = t
            .find(|c: char| {
                !(c.is_ascii_digit() || c == '.' || c == '-' || c == '+' || c == 'e' || c == 'E')
            })
            .unwrap_or(t.len());
        if let Ok(v) = t[..end].parse::<f32>() {
            vals[i] = v;
            got += 1;
        } else if end > 0 {
            break;
        }
    }
    if got >= 3 {
        out.extend_from_slice(
            format!(
                "pose={tsv:.6} {:.4} {:.4} {:.4} {:.4} {:.4} {:.4}\n",
                vals[0], vals[1], vals[2], vals[3], vals[4], vals[5]
            )
            .as_bytes(),
        );
    }
    out
}

const FF: &[u8] = b"AC4 first frame: ";
const CC: &[u8] = b"Ac4DecWrapper: channel_config(0x";

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Ac4Slot {
    pub pid: i32,
    pub tid: i32,
    pub ch: i32,
    pub kind: i32,
    pub ch_at: i64,
    pub kind_at: i64,
}

pub struct Ac4State {
    pub first: [Ac4Slot; 16],
    pub seen: [(i64, i64, i64); 2],
}

impl Default for Ac4State {
    fn default() -> Self {
        Self {
            first: [Ac4Slot::default(); 16],
            seen: [(0, 0, 0); 2],
        }
    }
}

fn stamp(l: &[u8]) -> i64 {
    let s = String::from_utf8_lossy(l);
    let mut it = s.split_ascii_whitespace();
    let Some(md_s) = it.next() else {
        return 0;
    };
    let Some((mo_s, d_s)) = md_s.split_once('-') else {
        return 0;
    };
    let Some(time_s) = it.next() else {
        return 0;
    };
    let (Some(h_s), Some(mi_s)) = (time_s.split_once(':'), time_s.rsplit_once(':')) else {
        return 0;
    };
    let (Some(sec_s), Some(ms_s)) = (mi_s.0.split_once(':'), mi_s.1.split_once('.')) else {
        return 0;
    };
    let (Some(mo), Some(d), Some(h), Some(mi), Some(sec), Some(ms)) = (
        c_atoi64(mo_s),
        c_atoi64(d_s),
        c_atoi64(h_s.0),
        c_atoi64(sec_s.0),
        c_atoi64(sec_s.1),
        c_atoi64(ms_s.1),
    ) else {
        return 0;
    };
    ((((mo * 32 + d) * 24 + h) * 60 + mi) * 60 + sec) * 1000 + ms + 1
}

fn not_older(a: i64, b: i64) -> bool {
    const HALF: i64 = 6 * 32 * 86400000;
    if b == 0 {
        return true;
    }
    if a == 0 {
        return false;
    }
    if a >= b { a - b < HALF } else { b - a > HALF }
}

impl Ac4State {
    fn slot_of(&mut self, pid: i32, t: i32) -> Option<&mut Ac4Slot> {
        let mut spare = None;
        for (i, s) in self.first.iter().enumerate() {
            if s.pid == pid && s.tid == t {
                return Some(&mut self.first[i]);
            }
            if s.tid == 0 && spare.is_none() {
                spare = Some(i);
            }
        }
        let i = spare?;
        self.first[i] = Ac4Slot {
            pid,
            tid: t,
            ..Ac4Slot::default()
        };
        Some(&mut self.first[i])
    }

    pub fn learn(&mut self, text: &[u8], pid: i32, tid: &[i32]) {
        for line in lines(text) {
            let ff = find(line, FF).is_some();
            let cc = !ff && find(line, CC).is_some();
            if !ff && !cc {
                continue;
            }
            let mut l = line.to_vec();
            l.truncate(255);
            let s = String::from_utf8_lossy(&l);
            let (k, t) = match parse_two_ints_after_two_words(&s) {
                Some((lp, t)) if lp == pid => {
                    (tid.iter().position(|&x| x == t).unwrap_or(tid.len()), t)
                }
                _ => (tid.len(), 0),
            };
            let at = stamp(&l);
            if k >= tid.len() {
                continue;
            }
            let needle = if ff { FF } else { CC };
            let Some(m) = find(&l, needle) else {
                continue;
            };
            if ff {
                let mut obj = -1;
                if let Some(o) = find(&l[m..], b", objects ") {
                    let tail = String::from_utf8_lossy(&l[m + o + 10..]);
                    if c_atoi64(&tail).is_none() {
                        obj = -1;
                    } else {
                        obj = c_atoi(&tail);
                    }
                }
                let tail = String::from_utf8_lossy(&l[m + FF.len()..]);
                let Some(ch) = c_atoi64(&tail) else {
                    continue;
                };
                if ch > 0 {
                    if let Some(f) = self.slot_of(pid, t) {
                        if not_older(at, f.ch_at) {
                            f.ch = if obj >= 0 {
                                if obj == 0 { 1 } else { 2 }
                            } else if ch == 2 {
                                1
                            } else {
                                2
                            };
                            f.ch_at = at;
                        }
                    }
                }
            } else {
                let tail = &l[m + CC.len()..];
                let Some((v, used)) = parse_hex_prefix(&String::from_utf8_lossy(tail)) else {
                    continue;
                };
                if !tail[used..].starts_with(b") in dlb_ac4dec_v2_decode") {
                    continue;
                }
                if let Some(f) = self.slot_of(pid, t) {
                    if not_older(at, f.kind_at) {
                        f.kind = if v == 8 || v == 10 {
                            1
                        } else if v == 0 {
                            2
                        } else {
                            3
                        };
                        f.kind_at = at;
                    }
                }
            }
        }
    }

    pub fn learn_from_logs(
        &mut self,
        plat: &dyn Platform,
        cfg: &Config,
        pid: i32,
        tid: &[i32],
        unknown: bool,
    ) {
        let arg = format!("--pid={pid}");
        let logcat_args = [
            "-d",
            "-b",
            "main",
            "-v",
            "threadtime",
            arg.as_str(),
            "-s",
            "DolbyFix:I",
            "Ac4DecWrapper:D",
        ];
        if let Some(b) = plat.logcat(&logcat_args) {
            self.learn(&b, pid, tid);
        } else {
            eprintln!("LEARNNONE");
        }
        for f in 0..2 {
            let name = format!(
                "{}/codec.log{}",
                cfg.logs_dir,
                if f == 0 { "" } else { ".1" }
            );
            let meta = match plat.stat_meta(&name) {
                Some(m) => m,
                None => {
                    self.seen[f] = (0, 0, 0);
                    continue;
                }
            };
            let cur = (meta.1 as i64, meta.2, meta.3);
            if self.seen[f] == cur && !unknown {
                continue;
            }
            if let Ok(b) = std::fs::read(&name) {
                let b = &b[..b.len().min(512 << 10)];
                self.learn(b, pid, tid);
            }
            self.seen[f] = cur;
        }
    }

    pub fn ac4(&mut self, plat: &dyn Platform, cfg: &Config) -> Vec<u8> {
        let pid = plat.service_pid("mio-dolby-codec");
        let mut tid: Vec<i32> = Vec::new();
        let mut run0: Vec<u64> = Vec::new();
        for t in plat.proc_task_ids(pid as u32) {
            if tid.len() >= 16 {
                break;
            }
            let comm = plat
                .read_proc(pid as u32, &format!("task/{t}/comm"))
                .unwrap_or_default();
            if !comm.contains("ac4.de") {
                continue;
            }
            let v = thread_run(plat, cfg, pid, t as i32);
            if v == 0 {
                continue;
            }
            tid.push(t as i32);
            run0.push(v);
        }
        let n = tid.len();
        let mut busy = vec![false; n];
        let mut nbusy = 0i32;
        for _ in 0..12 {
            if n == 0 || nbusy > 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
            for i in 0..n {
                let v = thread_run(plat, cfg, pid, tid[i]);
                if v != 0 && v != run0[i] {
                    busy[i] = true;
                    nbusy += 1;
                }
            }
        }
        for j in 0..16 {
            let live = self.first[j].pid == pid && tid.contains(&self.first[j].tid);
            if !live {
                self.first[j] = Ac4Slot::default();
            }
        }
        let mut noobj = 0;
        let mut kinds = [0i32; 4];
        if nbusy > 0 {
            let unknown = (0..n)
                .any(|i| busy[i] && !self.first.iter().any(|f| f.tid == tid[i] && f.kind != 0));
            self.learn_from_logs(plat, cfg, pid, &tid, unknown);
            for i in 0..n {
                if !busy[i] {
                    continue;
                }
                if let Some(f) = self.first.iter().find(|f| f.tid == tid[i]) {
                    if f.ch == 1 {
                        noobj += 1;
                    }
                    if (1..=3).contains(&f.kind) {
                        kinds[f.kind as usize] += 1;
                    }
                }
            }
        }
        format!(
            "ac4 {} {} {} {} {} {}\n",
            nbusy,
            (n > 0) as i32,
            noobj,
            kinds[1],
            kinds[2],
            kinds[3]
        )
        .into_bytes()
    }
}

fn thread_run(_plat: &dyn Platform, cfg: &Config, pid: i32, t: i32) -> u64 {
    let path = format!("{}/{}/task/{}/schedstat", cfg.proc_root, pid, t);
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| {
            s.split_ascii_whitespace()
                .next()
                .map(|v| c_atoi64(v).unwrap_or(0) as u64)
        })
        .unwrap_or(0)
}

pub fn ac4cfg(plat: &dyn Platform) -> Vec<u8> {
    let ims = plat
        .property_get("debug.mio.dolby.ac4ims")
        .unwrap_or_default();
    let ims = if ims == "1" { 1 } else { 0 };
    let tune = plat
        .property_get("debug.mio.dolby.ac4tune")
        .unwrap_or_default();
    let tune = if tune.len() == 1 && tune.as_bytes()[0].is_ascii_digit() {
        tune.as_bytes()[0] - b'0'
    } else {
        0
    };
    let mc = plat
        .property_get("debug.mio.dolby.ac4mc")
        .unwrap_or_default();
    let mc = if mc == "12" { 1 } else { 0 };
    format!("ac4cfg {ims} {tune} {mc}\n").into_bytes()
}

pub fn hrircfg(plat: &dyn Platform, _cfg: &Config) -> Vec<u8> {
    let out = plat.run_sh(&["status"], 5000);
    let parsed = out
        .as_deref()
        .and_then(|b| parse_hrircfg(&String::from_utf8_lossy(b)))
        .filter(|(want, now)| (0..=3).contains(want) && (0..=3).contains(now));
    match parsed {
        Some((want, now)) => format!("hrircfg {want} {now}\n").into_bytes(),
        None => b"hrircfg ? ?\n".to_vec(),
    }
}

pub fn audio_name(path: &str, music: &str) -> bool {
    const EXT: &[&str] = &[
        "flac", "mp3", "m4a", "m4b", "mp4", "mkv", "mka", "webm", "mov", "ts", "m2ts", "wav",
        "wave", "ec3", "eac3", "ac3", "ac4", "ogg", "oga", "opus", "aac", "ape", "dsf", "dff",
        "wv", "tta", "aif", "aiff", "caf", "alac", "wma", "mlp", "thd", "dts", "mp2", "amr",
    ];
    let allowed = path.starts_with(music)
        || (path.starts_with("/mnt/") && !path.starts_with("/mnt/expand/"))
        || path.starts_with("/data/media/");
    if !allowed {
        return false;
    }
    let Some(dot) = path.rfind('.') else {
        return false;
    };
    let ext = &path[dot + 1..];
    EXT.iter().any(|e| ext.eq_ignore_ascii_case(e))
}
