//! AC-4 `dac4`（ETSI TS 103 190-2 附录 E.6）与 E-AC3 `dec3` 的只读判别。
//!
//! 对应 `app/src/org/lunaris/dolby/info/Ac4Dsi.java`：在 MP4 `moov` 树里找唯一的
//! v0 音轨条目及其唯一配置盒，再按 E.6 逐位解析节目版本，分出 IMS / A-JOC / E-AC3 JOC。
//! Java 的 `IndexOutOfBoundsException` 控制流在这里全部换成 `Option`/空 `Info`，
//! 不 panic；US_ASCII 非 ASCII 字节映射为 `'?'`；`Bits.r(n)` 保持 Java 的逐位左移序。

use std::io::{Error, ErrorKind};

/// 按位置读文件。返回读取字节数；`<=0`（含 0 与 -1）视为失败。
pub trait Ac4In {
    fn read(&self, pos: u64, buf: &mut [u8], off: usize, len: usize) -> Result<i32, Error>;
}

/// 内存实现：测试与黄金 fixture 用。越界读返回 `Err`，位置到末尾返回 0。
#[derive(Clone, Debug, Default)]
pub struct MemoryIn {
    pub data: Vec<u8>,
    pub size: u64,
}

impl MemoryIn {
    pub fn new(data: Vec<u8>) -> Self {
        let size = data.len() as u64;
        Self { data, size }
    }
}

impl Ac4In for MemoryIn {
    fn read(&self, pos: u64, buf: &mut [u8], off: usize, len: usize) -> Result<i32, Error> {
        if len == 0 {
            return Ok(0);
        }
        let end = self.size;
        if pos >= end {
            return Ok(0);
        }
        let avail = end - pos;
        let want = (len as u64).min(avail);
        let want = want as usize;
        if off + want > self.data.len() {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "ac4 read buffer overrun",
            ));
        }
        buf[off..off + want].copy_from_slice(&self.data[pos as usize..pos as usize + want]);
        if want < len {
            return Err(Error::new(ErrorKind::UnexpectedEof, "ac4 read short"));
        }
        Ok(want as i32)
    }
}

pub const MAX_MOOV: u64 = 8 << 20;

/// 盒信息：类型四字节位置、内容起点、盒终点（不含）。
#[derive(Clone, Copy, Debug)]
struct BoxAt {
    type_pos: usize,
    data_start: usize,
    end: usize,
}

/// 结构与 Java `Info` 一致。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Info {
    pub ims: bool,
    pub ajoc: bool,
    pub objects: i32,
}

/// 在文件里找 `moov/trak/mdia/minf/stbl/stsd` 下唯一一个 `entryType` 类型的 v0 音轨条目，
/// 返回它直接包含的唯一一个 `configType` 配置盒的内容。找不到或结构畸形返回 `None`。
pub fn find(
    reader: &dyn Ac4In,
    size: u64,
    entry_type: &str,
    config_type: &str,
) -> Result<Option<Vec<u8>>, Error> {
    let mut h = [0u8; 16];
    let mut pos = 0u64;
    let mut budget = 8192i32;
    while size - pos >= 8 && budget > 0 {
        budget -= 1;
        if !full(reader, pos, &mut h, 0, 8)? {
            return Ok(None);
        }
        let mut len = u32(&h, 0);
        let mut hd = 8usize;
        if len == 1 {
            if !full(reader, pos + 8, &mut h, 8, 8)? {
                return Ok(None);
            }
            len = (u32(&h, 8) << 32) | u32(&h, 12);
            hd = 16;
        } else if len == 0 {
            len = size - pos;
        }
        if len < hd as u64 || len > size - pos {
            return Ok(None);
        }
        if h[4] == b'm' && h[5] == b'o' && h[6] == b'o' && h[7] == b'v' {
            if len - hd as u64 > MAX_MOOV {
                return Ok(None);
            }
            let mlen = (len - hd as u64) as usize;
            let mut m = vec![0u8; mlen];
            if !full(reader, pos + hd as u64, &mut m, 0, mlen)? {
                return Ok(None);
            }
            return Ok(scan_moov(&m, entry_type, config_type));
        }
        pos += len;
    }
    Ok(None)
}

fn full(
    reader: &dyn Ac4In,
    pos: u64,
    buf: &mut [u8],
    off: usize,
    len: usize,
) -> Result<bool, Error> {
    let mut got = 0usize;
    while got < len {
        let n = reader.read(pos + got as u64, buf, off + got, len - got)?;
        if n <= 0 {
            return Ok(false);
        }
        got += n as usize;
    }
    Ok(true)
}

fn u32(b: &[u8], i: usize) -> u64 {
    ((b[i] as u64) << 24) | ((b[i + 1] as u64) << 16) | ((b[i + 2] as u64) << 8) | (b[i + 3] as u64)
}

fn box_at(m: &[u8], pos: usize, end: usize) -> Option<BoxAt> {
    if pos < 0 || end > m.len() || pos + 8 > end {
        return None;
    }
    let mut len = u32(m, pos);
    let mut hd = 8usize;
    if len == 1 {
        if pos + 16 > end {
            return None;
        }
        len = (u32(m, pos + 8) << 32) | u32(m, pos + 12);
        hd = 16;
    } else if len == 0 {
        len = (end - pos) as u64;
    }
    if len < hd as u64 || len > (end - pos) as u64 {
        return None;
    }
    Some(BoxAt {
        type_pos: pos + 4,
        data_start: pos + hd,
        end: pos + len as usize,
    })
}

/// Java `new String(bytes, US_ASCII)`：非 ASCII 字节（>=0x80）由 CharsetDecoder
/// 替换为 U+FFFD（JDK 17 实测，见 `tools/gen_ac4_fixture.java` 的 US_ASCII 用例）。
fn type4(m: &[u8], type_pos: usize) -> String {
    let mut s = String::with_capacity(4);
    for i in 0..4 {
        s.push(if m[type_pos + i] < 0x80 {
            m[type_pos + i] as char
        } else {
            '\u{FFFD}'
        });
    }
    s
}

#[derive(Clone, Debug)]
struct Scan {
    entry: String,
    config: String,
    budget: i32,
    targets: i32,
    lo: i64,
    hi: usize,
    invalid: bool,
}

impl Scan {
    fn new(entry: &str, config: &str) -> Self {
        Self {
            entry: entry.to_string(),
            config: config.to_string(),
            budget: 8192,
            targets: 0,
            lo: -1,
            hi: 0,
            invalid: false,
        }
    }
}

const PATH: [&str; 5] = ["trak", "mdia", "minf", "stbl", "stsd"];

fn scan_moov(m: &[u8], entry_type: &str, config_type: &str) -> Option<Vec<u8>> {
    let mut s = Scan::new(entry_type, config_type);
    walk(m, 0, m.len(), 0, &mut s);
    if s.invalid || s.targets != 1 || s.lo < 0 {
        return None;
    }
    let lo = s.lo as usize;
    let hi = s.hi;
    Some(m[lo..hi].to_vec())
}

fn walk(m: &[u8], mut pos: usize, end: usize, depth: usize, s: &mut Scan) {
    let want = PATH[depth];
    let mut seen = 0i32;
    while end - pos >= 8 {
        let Some(b) = box_at(m, pos, end) else {
            s.invalid = true;
            return;
        };
        s.budget -= 1;
        if s.budget < 0 {
            s.invalid = true;
            return;
        }
        let next = b.end;
        pos = next;
        if type4(m, b.type_pos) != want {
            continue;
        }
        seen += 1;
        if seen > 1 && depth > 0 {
            s.invalid = true;
            return;
        }
        if depth == PATH.len() - 1 {
            scan_stsd(m, b.data_start, b.end, s);
        } else {
            walk(m, b.data_start, b.end, depth + 1, s);
        }
        if s.invalid {
            return;
        }
    }
    if pos != end {
        s.invalid = true;
    }
}

fn scan_stsd(m: &[u8], start: usize, end: usize, s: &mut Scan) {
    let mut p = start;
    if p + 8 > end || m[p] != 0 {
        s.invalid = true;
        return;
    }
    let count = u32(m, p + 4);
    if count < 1 || count > 64 {
        s.invalid = true;
        return;
    }
    p += 8;
    let mut entries = 0i64;
    let mut targets_here = 0i64;
    let mut lo = -1i64;
    let mut hi = 0usize;
    for _ in 0..count {
        let Some(e) = box_at(m, p, end) else {
            s.invalid = true;
            return;
        };
        s.budget -= 1;
        if s.budget < 0 {
            s.invalid = true;
            return;
        }
        p = e.end;
        entries += 1;
        if type4(m, e.type_pos) != s.entry {
            continue;
        }
        targets_here += 1;
        s.targets += 1;
        let q = e.data_start;
        let qe = e.end;
        if qe - q < 28 || m[q + 8] != 0 || m[q + 9] != 0 {
            s.invalid = true;
            return;
        }
        let mut cfgs = 0i64;
        let mut c = q + 28;
        while qe - c >= 8 {
            let Some(b) = box_at(m, c, qe) else {
                s.invalid = true;
                return;
            };
            s.budget -= 1;
            if s.budget < 0 {
                s.invalid = true;
                return;
            }
            c = b.end;
            if type4(m, b.type_pos) != s.config {
                continue;
            }
            cfgs += 1;
            if cfgs > 1 {
                s.invalid = true;
                return;
            }
            lo = b.data_start as i64;
            hi = b.end;
        }
        if c != qe {
            s.invalid = true;
            return;
        }
    }
    if p != end {
        s.invalid = true;
        return;
    }
    if targets_here > 0 && entries == targets_here && lo >= 0 && s.lo < 0 {
        s.lo = lo;
        s.hi = hi;
    }
}

/// 解析结果是否 IMS。
pub fn ims(d: &[u8]) -> bool {
    parse(d).ims
}

/// 严格按 E.6 读 `dac4`。读坏、版本不认识、配置不支持都返回空 `Info`（不 panic）。
pub fn parse(d: &[u8]) -> Info {
    let empty = Info::default();
    if d.len() < 3 {
        return empty;
    }
    let mut pres: Vec<Presentation> = Vec::new();
    let mut bits = Bits::new(d);
    let Some(ver) = bits.r(3) else {
        return empty;
    };
    let Some(bsv) = bits.r(7) else {
        return empty;
    };
    if bits.r(1).is_none() || bits.r(4).is_none() {
        return empty;
    }
    let Some(npres) = bits.r(9) else {
        return empty;
    };
    if ver != 1 || npres < 1 || npres > 2 {
        return empty;
    }
    if bsv > 1 && bits.r(1) == Some(1) {
        if bits.r(16).is_none() {
            return empty;
        }
        if bits.r(1) == Some(1) && bits.skip(128).is_none() {
            return empty;
        }
    }
    if bits.r(2).is_none() || bits.skip(32).is_none() || bits.skip(32).is_none() {
        return empty;
    }
    if bits.align().is_none() {
        return empty;
    }
    for _ in 0..npres {
        let Some(pv) = bits.r(8) else {
            return empty;
        };
        let mut pb = bits.r(8).unwrap_or(0);
        if pb == 255 {
            let extra = bits.r(16);
            match extra {
                Some(x) => pb += x,
                None => return empty,
            }
        }
        if pv != 1 && pv != 2 {
            return empty;
        }
        let start = bits.pos;
        if start + (pb as u64) * 8 > d.len() as u64 * 8 {
            return empty;
        }
        let mut sub = Bits::new_range(d, start, start + (pb as u64) * 8);
        let Some(one) = presentation(&mut sub, pv as i32) else {
            return empty;
        };
        pres.push(one);
        bits.pos = start + (pb as u64) * 8;
    }
    conclude(pres)
}

#[derive(Clone, Copy, Debug)]
struct Presentation {
    version: i32,
    group: i32,
    ch_mode: i32,
    pre_virtualized: bool,
    enabled: bool,
    ajoc: bool,
    substreams: i32,
    objects: i32,
}

impl Presentation {
    fn ims_shape(&self) -> bool {
        self.version == 2 && self.group >= 0 && self.ch_mode == 1 && self.pre_virtualized
    }
}

fn conclude(pres: Vec<Presentation>) -> Info {
    let mut info = Info::default();
    let mut on: Vec<Presentation> = Vec::new();
    for p in pres {
        if !p.enabled {
            continue;
        }
        if p.ims_shape() && p.ajoc {
            continue;
        }
        on.push(p);
    }
    if on.len() == 1 {
        let p = on[0];
        if p.ims_shape() {
            info.ims = true;
            return info;
        }
        if p.ajoc {
            info.ajoc = true;
            info.objects = if p.substreams == 1 { p.objects } else { 0 };
        }
        return info;
    }
    if on.len() == 2 {
        let (a, c) = (on[0], on[1]);
        if a.version == 2
            && c.version == 1
            && a.ims_shape()
            && !a.ajoc
            && c.group == a.group
            && c.ch_mode == 1
            && !c.pre_virtualized
            && !c.ajoc
        {
            info.ims = true;
        }
    }
    info
}

fn presentation(b: &mut Bits, pv: i32) -> Option<Presentation> {
    let mut out = Presentation {
        version: pv,
        group: -1,
        ch_mode: -1,
        pre_virtualized: false,
        enabled: true,
        ajoc: false,
        substreams: 0,
        objects: 0,
    };
    let Some(cfg) = b.r(5) else {
        return None;
    };
    if cfg == 6 || (cfg > 5 && cfg != 0x1f) {
        return None;
    }
    if b.r(3).is_none() {
        return None;
    }
    if b.r(1) == Some(1) {
        let Some(g) = b.r(5) else {
            return None;
        };
        out.group = g as i32;
    }
    if b.r(2).is_none() || b.r(2).is_none() || b.r(5).is_none() || b.r(10).is_none() {
        return None;
    }
    if b.r(1) == Some(1) {
        let Some(cm) = b.r(5) else {
            return None;
        };
        out.ch_mode = cm as i32;
        if (11..=14).contains(&out.ch_mode) {
            if b.r(1).is_none() || b.r(2).is_none() {
                return None;
            }
        }
        if b.r(24).is_none() {
            return None;
        }
    }
    if b.r(1) == Some(1) {
        if b.r(1) == Some(1) && b.r(2).is_none() {
            return None;
        }
    }
    if b.r(1) == Some(1) {
        let Some(en) = b.r(1) else {
            return None;
        };
        out.enabled = en == 1;
        let Some(n) = b.r(8) else {
            return None;
        };
        if b.skip(8 * n as i64).is_none() {
            return None;
        }
    }
    if cfg == 0x1f {
        if !group(b, &mut out) {
            return None;
        }
    } else {
        if b.r(1).is_none() {
            return None;
        }
        let n = if cfg <= 2 {
            2
        } else if cfg <= 4 {
            3
        } else {
            let Some(x) = b.r(3) else { return None };
            x + 2
        };
        for _ in 0..n {
            if !group(b, &mut out) {
                return None;
            }
        }
    }
    let Some(pv1) = b.r(1) else {
        return None;
    };
    out.pre_virtualized = pv1 == 1;
    if b.r(1) == Some(1) {
        let Some(emdf) = b.r(7) else {
            return None;
        };
        for _ in 0..emdf {
            if b.r(5).is_none() || b.r(10).is_none() {
                return None;
            }
        }
    }
    if b.r(1) == Some(1) {
        if b.r(2).is_none() || b.skip(32).is_none() || b.skip(32).is_none() {
            return None;
        }
    }
    if b.r(1) == Some(1) {
        if b.align().is_none() {
            return None;
        }
        let Some(n16) = b.r(16) else {
            return None;
        };
        if b.skip(8 * n16 as i64).is_none() {
            return None;
        }
        let Some(n5) = b.r(5) else {
            return None;
        };
        if b.skip(11 * n5 as i64).is_none() {
            return None;
        }
    }
    if b.align().is_none() {
        return None;
    }
    Some(out)
}

fn group(b: &mut Bits, out: &mut Presentation) -> bool {
    if b.r(1).is_none() || b.r(1).is_none() {
        return false;
    }
    let Some(cc) = b.r(1) else {
        return false;
    };
    let Some(n) = b.r(8) else {
        return false;
    };
    if n == 0 || n > 64 {
        return false;
    }
    out.substreams += n as i32;
    for _ in 0..n {
        if b.r(2).is_none() {
            return false;
        }
        if b.r(1) == Some(1) && b.r(5).is_none() {
            return false;
        }
        if cc == 1 {
            if b.r(24).is_none() {
                return false;
            }
        } else {
            if b.r(1) == Some(1) {
                out.ajoc = true;
                if b.r(1) == Some(0) && b.r(4).is_none() {
                    return false;
                }
                let Some(o) = b.r(6) else {
                    return false;
                };
                out.objects = o as i32 + 1;
            }
            if b.r(4).is_none() {
                return false;
            }
        }
    }
    if b.r(1) == Some(1) {
        if b.r(3).is_none() {
            return false;
        }
        if b.r(1) == Some(1) {
            let Some(nl) = b.r(6) else {
                return false;
            };
            if nl < 2 || nl >= 42 {
                return false;
            }
            if b.skip(8 * nl as i64).is_none() {
                return false;
            }
        }
    }
    true
}

/// `dec3`（EC3SpecificBox 内容）里有没有 JOC 扩展。截断/没有/零标记返回 false。
pub fn dec3_joc(b: &[u8]) -> bool {
    if b.len() < 5 {
        return false;
    }
    let n = (b[1] & 7) + 1;
    let mut pos = 2usize;
    for _ in 0..n {
        if pos + 3 > b.len() {
            return false;
        }
        let fscod = (b[pos] & 0xff) >> 6;
        let bsid = (b[pos] >> 1) & 0x1f;
        if fscod == 3 || bsid > 16 || bsid == 0 {
            return false;
        }
        let dep = (b[pos + 2] >> 1) & 15;
        pos += 3 + if dep != 0 { 1 } else { 0 };
    }
    if pos + 2 > b.len() {
        return false;
    }
    if (b[pos] & 1) != 1 {
        return false;
    }
    let complexity = b[pos + 1] & 0xff;
    complexity >= 1 && complexity <= 16
}

#[derive(Clone, Debug)]
struct Bits {
    d: Vec<u8>,
    pos: u64,
    end: u64,
}

impl Bits {
    fn new(d: &[u8]) -> Self {
        Self {
            d: d.to_vec(),
            pos: 0,
            end: d.len() as u64 * 8,
        }
    }

    fn new_range(d: &[u8], pos: u64, end: u64) -> Self {
        Self {
            d: d.to_vec(),
            pos,
            end,
        }
    }

    fn r(&mut self, n: i64) -> Option<u32> {
        if n <= 0 || self.pos + n as u64 > self.end {
            return None;
        }
        let mut v: u32 = 0;
        for _ in 0..n {
            let byte = self.d[(self.pos >> 3) as usize];
            v = (v << 1) | ((byte >> (7 - (self.pos & 7))) & 1) as u32;
            self.pos += 1;
        }
        Some(v)
    }

    fn skip(&mut self, n: i64) -> Option<()> {
        if n < 0 || self.pos + n as u64 > self.end {
            return None;
        }
        self.pos += n as u64;
        Some(())
    }

    fn align(&mut self) -> Option<()> {
        let a = (self.pos + 7) & !7;
        if a > self.end {
            return None;
        }
        self.pos = a;
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem(data: Vec<u8>) -> MemoryIn {
        MemoryIn::new(data)
    }

    #[test]
    fn parse_null_or_short_returns_empty() {
        assert_eq!(parse(&[]), Info::default());
        assert_eq!(parse(&[0, 0]), Info::default());
        assert!(!parse(&[0, 0, 0]).ims);
    }

    #[test]
    fn parse_garbage_does_not_panic() {
        let mut v = vec![0xffu8; 64];
        v[0] = 1;
        let info = parse(&v);
        assert_eq!(info, Info::default());
    }

    #[test]
    fn find_missing_returns_none() {
        let reader = mem(vec![0u8; 16]);
        let out = find(&reader, 16, "dac4", "dec3").unwrap();
        assert_eq!(out, None);
    }

    #[test]
    fn dec3_joc_positive_and_negative() {
        assert!(dec3_joc(&[0, 0, 0x02, 0x00, 0x01, 0x05, 0x03]));
        assert!(!dec3_joc(&[0, 0, 0x02, 0x00, 0x00, 0x05]));
        assert!(!dec3_joc(&[0, 0, 0x02, 0x00]));
        assert!(!dec3_joc(&[]));
    }

    #[test]
    fn ims_false_on_garbage() {
        assert!(!ims(&[0xff; 8]));
    }
}
