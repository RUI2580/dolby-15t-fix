//! SOFA 房间模型（`SPAT_AUDIOX_ROOMMODEL_*.bin`，429420 字节，int16，无校验）的格式层。
//!
//! 纯 std 移植自 `tools/spatializer/sofa2room.py` 的**格式/算法**部分：
//! 分段偏移与头字段校验、[`node_dirs`] 球面查表反推 250 节点方向、
//! HRIR 段读写、int16 量化（banker's rounding）。
//!
//! 明确**不包含** SOFA 插值/重采样层（`onset` / `band_energy` / `unit` / `pick` /
//! `main` 的卷积、重采样、时间/电平对齐），这些依赖 numpy/h5py/scipy，且缺 SOFA
//! 输入文件，留待后续阶段。

/// 房间模型固定字节数。
pub const SIZE: usize = 429420;
/// 早期反射 BRIR 头偏移（不动）。
pub const BRIR_HDR: usize = 0x0000_0000;
/// 直达声 HRIR 左头偏移（要校验 (250,1,256,1)）。
pub const HRIR_L_HDR: usize = 0x10008;
/// 直达声 HRIR 右头偏移（要校验 (250,1,256,1)）。
pub const HRIR_R_HDR: usize = 0x2f410;
/// HRIR 左数据起始（= HRIR_L_HDR + 8）。
pub const HRIR_L: usize = HRIR_L_HDR + 8; // 0x10010
/// HRIR 右数据起始（= HRIR_R_HDR + 8）。
pub const HRIR_R: usize = HRIR_R_HDR + 8; // 0x2f418
/// 左右附加延迟偏移（不动）。
pub const DELAY_OFF: usize = 0x4e818;
/// 球面快速查表偏移（FT）。
pub const FT_OFF: usize = 0x4ec00;
/// 三角剖分偏移（SG）。
pub const SG_OFF: usize = 0x675d0;
/// 节点数。
pub const N: usize = 250;
/// 每节点 tap 数。
pub const TAPS: usize = 256;
/// 球面查表项数。
pub const FT_COUNT: usize = 12602;
/// 三角剖分项数（固定校验）。
pub const NTRI: i16 = 496;
/// hrir.sh `dd` 覆盖区域长度：`bs=8 seek=8194 count=32001` → 8*8194=0x10010 起 8*32001 字节。
pub const REGION_LEN: usize = 256_008;

/// 房间模型格式层错误。
#[derive(Debug)]
pub enum Error {
    /// 长度不等于 [`SIZE`]。
    BadSize(usize),
    /// 头字段与预期不符。
    BadHeader(&'static str),
    /// 三角剖分项数不等于 496。
    BadNtri(i16),
    /// 节点方向没有全部解出来（缺节点或不覆盖 0..250）。
    BadNodeDirs,
    /// 偏移越界或长度不足。
    ShortData(usize),
    /// 量化值超出 int16 范围（对应 Python `peak > 32767` 提前退出）。
    BadQuantize(f64),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::BadSize(n) => write!(f, "房间模型长度不对：{n}（应为 {SIZE}）"),
            Error::BadHeader(name) => write!(f, "头字段不符：{name}"),
            Error::BadNtri(n) => write!(f, "三角剖分项数不对：{n}（应为 {NTRI}）"),
            Error::BadNodeDirs => write!(f, "节点方向没有全部解出来，文件格式和预期不同"),
            Error::ShortData(need) => write!(f, "数据不足：至少需要 {need} 字节"),
            Error::BadQuantize(x) => write!(f, "量化值 {x} 超出 int16 范围"),
        }
    }
}

impl std::error::Error for Error {}

/// 结果类型。
pub type Result<T> = std::result::Result<T, Error>;

/// 从 `d` 的 `off` 处读一个 little-endian i16。
fn read_i16(d: &[u8], off: usize) -> Result<i16> {
    let b = d
        .get(off..off + 2)
        .ok_or_else(|| Error::ShortData(off + 2))?;
    Ok(i16::from_le_bytes([b[0], b[1]]))
}

/// 读取 `[off, off+len)` 字节切片，越界返回 Err。
fn read_slice(d: &[u8], off: usize, len: usize) -> Result<&[u8]> {
    d.get(off..off + len)
        .ok_or_else(|| Error::ShortData(off + len))
}

/// 校验房间模型长度与 HRIR 头字段。
///
/// 对应 Python `main()` 的
/// `if len(d) != SIZE or struct.unpack_from('<4h', d, 0x10008) != (250,1,256,1)`。
pub fn check(d: &[u8]) -> Result<()> {
    if d.len() != SIZE {
        return Err(Error::BadSize(d.len()));
    }
    let l = (
        read_i16(d, HRIR_L_HDR)?,
        read_i16(d, HRIR_L_HDR + 2)?,
        read_i16(d, HRIR_L_HDR + 4)?,
        read_i16(d, HRIR_L_HDR + 6)?,
    );
    if l != (250, 1, 256, 1) {
        return Err(Error::BadHeader("hrir_l"));
    }
    Ok(())
}

/// 读取三角剖分项数 `ntri`（SG 处的 i16）。
pub fn ntri(d: &[u8]) -> Result<i16> {
    read_i16(d, SG_OFF)
}

/// 读取并校验 HRIR 右头字段（0x2f410 的 (250,1,256,1)）。
pub fn check_hrir_r(d: &[u8]) -> Result<()> {
    let r = (
        read_i16(d, HRIR_R_HDR)?,
        read_i16(d, HRIR_R_HDR + 2)?,
        read_i16(d, HRIR_R_HDR + 4)?,
        read_i16(d, HRIR_R_HDR + 6)?,
    );
    if r != (250, 1, 256, 1) {
        return Err(Error::BadHeader("hrir_r"));
    }
    Ok(())
}

/// 反推 250 个节点的 (方位, 仰角)，度。对应 Python `node_dirs`。
///
/// 算法：球面查表 `FT`（12602 项，每项 4 个 i16：三角形索引 + 3 个权重）配合
/// 三角剖分表 `SG`（ntri 项，每项 3 个 i16 节点号）。格点序列为
/// `el=-85..=85 步长 5，每行 az=0..359` 再加 `(0,90)`、`(0,-90)`，共 12602 个。
/// 某节点在某格点权重满值（>=32760）即命中；极点优先，否则取
/// `min(key=(el%15!=0, az%5!=0))`。
pub fn node_dirs(d: &[u8]) -> Result<Vec<(i16, i16)>> {
    // 格点序列，长度 12602。
    let mut pts: Vec<(i16, i16)> = Vec::with_capacity(FT_COUNT);
    for el in (-85..=85).step_by(5) {
        for az in 0..360 {
            pts.push((az as i16, el as i16));
        }
    }
    pts.push((0, 90));
    pts.push((0, -90));
    assert_eq!(pts.len(), FT_COUNT);

    let ntri = read_i16(d, SG_OFF)?;
    if ntri != NTRI {
        return Err(Error::BadNtri(ntri));
    }
    if d.len() < SG_OFF + 2 + 6 * (ntri as usize) {
        return Err(Error::ShortData(SG_OFF + 2 + 6 * (ntri as usize)));
    }
    // 三角表：ntri 项，每项 3 个 i16。
    let mut tri: Vec<[i16; 3]> = Vec::with_capacity(ntri as usize);
    for i in 0..ntri as usize {
        let off = SG_OFF + 2 + 6 * i;
        tri.push([
            read_i16(d, off)?,
            read_i16(d, off + 2)?,
            read_i16(d, off + 4)?,
        ]);
    }

    use std::collections::HashMap;
    let mut hits: HashMap<i16, Vec<(i16, i16)>> = HashMap::new();
    for k in 0..FT_COUNT {
        let off = FT_OFF + 8 * k;
        if off + 8 > d.len() {
            return Err(Error::ShortData(off + 8));
        }
        let t = read_i16(d, off)?;
        let w1 = read_i16(d, off + 2)?;
        let w2 = read_i16(d, off + 4)?;
        let w3 = read_i16(d, off + 6)?;
        let tri3 = *tri.get(t as usize).ok_or(Error::BadNodeDirs)?;
        for (node, wi) in [(tri3[0], w1), (tri3[1], w2), (tri3[2], w3)] {
            if wi >= 32760 {
                hits.entry(node).or_default().push(pts[k]);
            }
        }
    }

    use std::collections::BTreeMap;
    let mut dirs: BTreeMap<i16, (i16, i16)> = BTreeMap::new();
    for (n, h) in hits {
        if let Some(pole) = h.iter().find(|p| p.1.abs() == 90) {
            dirs.insert(n, *pole);
        } else {
            // Python 的 min(key=(el%15!=0, az%5!=0))：先取 el 整除 15 者，再取 az 整除 5 者。
            // el 可能为负，用 Python 语义的非负取模判断整除（整除与否不受符号影响）。
            let chosen = h
                .iter()
                .min_by_key(|p| ((((p.1 % 15) + 15) % 15) != 0, (p.0 % 5) != 0))
                .copied()
                .ok_or(Error::BadNodeDirs)?;
            dirs.insert(n, chosen);
        }
    }
    // Python: if sorted(dirs) != list(range(N))
    let sorted: Vec<i16> = dirs.keys().copied().collect();
    let want: Vec<i16> = (0..N as i16).collect();
    if sorted != want {
        return Err(Error::BadNodeDirs);
    }
    Ok(dirs.into_values().collect())
}

/// 取 HRIR 左数据段（`[HRIR_L, HRIR_L + N*TAPS*2)`，128000 字节）。
pub fn hrir_l_bytes(d: &[u8]) -> Result<&[u8]> {
    read_slice(d, HRIR_L, N * TAPS * 2)
}

/// 取 HRIR 右数据段（`[HRIR_R, HRIR_R + N*TAPS*2)`，128000 字节）。
pub fn hrir_r_bytes(d: &[u8]) -> Result<&[u8]> {
    read_slice(d, HRIR_R, N * TAPS * 2)
}

/// 取 hrir.sh `dd` 覆盖区域（`[HRIR_L, HRIR_L + REGION_LEN)`，256008 字节）。
pub fn hrir_region(d: &[u8]) -> Result<&[u8]> {
    read_slice(d, HRIR_L, REGION_LEN)
}

/// 把 `src` 覆盖写入 hrir.sh `dd` 区域（`[HRIR_L, HRIR_L + REGION_LEN)`）。
///
/// 对应 `dd if=sadie_d2.hrir of=d2.bin bs=8 seek=8194 count=32001 conv=notrunc`：
/// 覆盖目标文件该区间，长度须等于 [`REGION_LEN`]。
pub fn write_hrir_region(d: &mut [u8], src: &[u8]) -> Result<()> {
    if src.len() != REGION_LEN {
        return Err(Error::ShortData(REGION_LEN));
    }
    let end = HRIR_L + REGION_LEN;
    if d.len() < end {
        return Err(Error::ShortData(end));
    }
    d[HRIR_L..end].copy_from_slice(src);
    Ok(())
}

/// int16 量化：banker's rounding（ties to even），越界返回 Err。
///
/// 对应 Python 主流程：先算 `peak = np.abs(new).max()`，`peak > 32767` 即 `sys.exit` 退出，
/// 否则 `np.round(new).astype('<i2')`（np.round 为半偶舍入）。
/// 越界语义是**提前退出**（非 clip 非 wrap），故这里对 `|x| > 32767` 返回 Err 与之对齐。
pub fn quantize_i16(x: f64) -> Result<i16> {
    if !x.is_finite() || x.abs() > 32767.0 {
        return Err(Error::BadQuantize(x));
    }
    let r = round_half_even(x);
    Ok(r as i16)
}

/// 半偶舍入（banker's rounding），返回 i64。
fn round_half_even(x: f64) -> i64 {
    let fl = x.floor();
    let diff = x - fl;
    if diff < 0.5 {
        fl as i64
    } else if diff > 0.5 {
        (fl + 1.0) as i64
    } else {
        let f = fl as i64;
        if f % 2 == 0 { f } else { f + 1 }
    }
}

/// 纯 std SHA-256（测试对拍用，不引入外部依赖）。
pub fn sha256(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[4 * i],
                chunk[4 * i + 1],
                chunk[4 * i + 2],
                chunk[4 * i + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut out = String::with_capacity(64);
    for v in h {
        out.push_str(&format!("{v:08x}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 与 Python driver 生成的合成缓冲区完全一致的确定性构造。
    /// 参考 `_tmp_2h2/gen_fixtures.py` 的 `synth()`。
    fn synth() -> Vec<u8> {
        let mut d = vec![0u8; SIZE];
        let w = |d: &mut [u8], off: usize, vals: [i16; 4]| {
            for (i, v) in vals.iter().enumerate() {
                write_i16(d, off + 2 * i, *v).unwrap();
            }
        };
        w(&mut d, BRIR_HDR, [16, 2, 1024, 1]);
        w(&mut d, HRIR_L_HDR, [250, 1, 256, 1]);
        w(&mut d, HRIR_R_HDR, [250, 1, 256, 1]);
        for k in 0..FT_COUNT {
            let off = FT_OFF + 8 * k;
            let t = (k % 496) as i16;
            let _ = write_i16(&mut d, off, t);
            let _ = write_i16(&mut d, off + 2, 32767);
            let _ = write_i16(&mut d, off + 4, 0);
            let _ = write_i16(&mut d, off + 6, 0);
        }
        let _ = write_i16(&mut d, SG_OFF, NTRI);
        for i in 0..NTRI as usize {
            let off = SG_OFF + 2 + 6 * i;
            let _ = write_i16(&mut d, off, (i % N) as i16);
            let _ = write_i16(&mut d, off + 2, ((i + 1) % N) as i16);
            let _ = write_i16(&mut d, off + 4, ((i + 2) % N) as i16);
        }
        let mut seed = 0x1234_5678u32;
        for off in [HRIR_L, HRIR_R] {
            for j in 0..(N * TAPS * 2) {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                d[off + j] = (seed >> 16) as u8;
            }
        }
        d
    }

    fn write_i16(d: &mut [u8], off: usize, v: i16) -> Result<()> {
        let b = v.to_le_bytes();
        d.get_mut(off..off + 2)
            .ok_or_else(|| Error::ShortData(off + 2))
            .map(|s| s.copy_from_slice(&b))
    }

    fn parse_kv(text: &str) -> std::collections::HashMap<String, String> {
        text.lines()
            .filter_map(|l| {
                let l = l.trim();
                if l.is_empty() || l.starts_with('#') {
                    return None;
                }
                let (k, v) = l.split_once('=')?;
                Some((k.trim().to_string(), v.trim().to_string()))
            })
            .collect()
    }

    #[test]
    fn header_fixture_values_match() {
        let kv = parse_kv(include_str!("../tests/data/sofa_headers.txt"));
        assert_eq!(kv["size"], SIZE.to_string());
        assert_eq!(kv["brir_hdr"], "16,2,1024,1");
        assert_eq!(kv["hrir_l_hdr"], "250,1,256,1");
        assert_eq!(kv["hrir_r_hdr"], "250,1,256,1");
        assert_eq!(kv["ntri"], NTRI.to_string());
        assert_eq!(kv["ft_count"], FT_COUNT.to_string());
        assert_eq!(kv["region_len"], REGION_LEN.to_string());
    }

    #[test]
    fn check_accepts_valid_model_and_rejects_bad() {
        let d = synth();
        assert!(check(&d).is_ok());
        assert!(check_hrir_r(&d).is_ok());
        // 长度不对
        assert!(matches!(check(&d[..100]), Err(Error::BadSize(100))));
        // 头字段改坏
        let mut bad = synth();
        write_i16(&mut bad, HRIR_L_HDR, 999).unwrap();
        assert!(matches!(check(&bad), Err(Error::BadHeader("hrir_l"))));
        // ntri 不对
        let mut bad2 = synth();
        write_i16(&mut bad2, SG_OFF, 100).unwrap();
        assert!(matches!(ntri(&bad2), Ok(100)));
        assert!(matches!(node_dirs(&bad2), Err(Error::BadNtri(100))));
    }

    #[test]
    fn node_dirs_matches_python_synth_fixture() {
        let d = synth();
        let dirs = node_dirs(&d).expect("node_dirs ok");
        assert_eq!(dirs.len(), N);
        let fixture = include_str!("../tests/data/sofa_node_dirs_synth.txt");
        let lines: Vec<&str> = fixture
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .collect();
        assert_eq!(lines.len(), N);
        for (i, line) in lines.iter().enumerate() {
            let mut it = line.split_whitespace();
            let az: i16 = it.next().unwrap().parse().unwrap();
            let el: i16 = it.next().unwrap().parse().unwrap();
            assert_eq!(dirs[i], (az, el), "node {i} 方向不符");
        }
    }

    #[test]
    fn node_dirs_d2_fixture_structure() {
        // d2.bin 是外部资产，测试不运行时依赖它；这里固化其 250 方向的结构与首尾。
        let fixture = include_str!("../tests/data/sofa_node_dirs_d2.txt");
        let dirs: Vec<(i16, i16)> = fixture
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .map(|l| {
                let mut it = l.split_whitespace();
                (
                    it.next().unwrap().parse::<i16>().unwrap(),
                    it.next().unwrap().parse::<i16>().unwrap(),
                )
            })
            .collect();
        assert_eq!(dirs.len(), N);
        // 首尾与极点（来自 Python driver 输出）
        assert_eq!(dirs[0], (0, 90));
        assert_eq!(dirs[1], (0, 75));
        assert_eq!(dirs[N - 1], (0, -90));
        // 极点各一
        assert!(dirs.iter().filter(|p| p.1 == 90).count() == 1);
        assert!(dirs.iter().filter(|p| p.1 == -90).count() == 1);
        // 节点唯一
        let mut seen = std::collections::BTreeSet::new();
        for p in &dirs {
            seen.insert(*p);
        }
        assert_eq!(seen.len(), N);
    }

    #[test]
    fn hrir_region_sha256_matches_synth_fixture() {
        let d = synth();
        let kv = parse_kv(include_str!("../tests/data/sofa_headers.txt"));
        let region = hrir_region(&d).unwrap();
        assert_eq!(region.len(), REGION_LEN);
        assert_eq!(sha256(region), kv["synth_hrir_region_sha256"]);
        let l = hrir_l_bytes(&d).unwrap();
        assert_eq!(sha256(l), kv["synth_hrir_l_sha256"]);
        let r = hrir_r_bytes(&d).unwrap();
        assert_eq!(sha256(r), kv["synth_hrir_r_sha256"]);
    }

    #[test]
    fn write_hrir_region_roundtrip() {
        let mut d = synth();
        let before = hrir_region(&d).unwrap().to_vec();
        // 改写 region 内容后读回，内容一致
        let mut src = before.clone();
        src[0] ^= 0xff;
        write_hrir_region(&mut d, &src).unwrap();
        assert_eq!(hrir_region(&d).unwrap(), &src[..]);
        // 长度不符返回 Err
        assert!(matches!(
            write_hrir_region(&mut d, &[0u8; 10]),
            Err(Error::ShortData(REGION_LEN))
        ));
    }

    #[test]
    fn quantize_matches_python_fixture() {
        let fixture = include_str!("../tests/data/sofa_quantize.txt");
        let cases: Vec<(f64, i16)> = fixture
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .map(|l| {
                let (a, b) = l.split_once(':').unwrap();
                (
                    a.trim().parse::<f64>().unwrap(),
                    b.trim().parse::<i16>().unwrap(),
                )
            })
            .collect();
        assert!(!cases.is_empty());
        for (x, want) in &cases {
            assert_eq!(quantize_i16(*x).unwrap(), *want, "量化 {x} 不符");
        }
        // 半偶舍入边界：0.5→0、1.5→2、2.5→2、-0.5→0、-1.5→-2、-2.5→-2
        assert_eq!(quantize_i16(0.5).unwrap(), 0);
        assert_eq!(quantize_i16(1.5).unwrap(), 2);
        assert_eq!(quantize_i16(2.5).unwrap(), 2);
        assert_eq!(quantize_i16(-0.5).unwrap(), 0);
        assert_eq!(quantize_i16(-1.5).unwrap(), -2);
        assert_eq!(quantize_i16(-2.5).unwrap(), -2);
        // 越界返回 Err（对应 Python peak>32767 退出）
        assert!(matches!(quantize_i16(32768.0), Err(Error::BadQuantize(_))));
        assert!(matches!(quantize_i16(-32769.0), Err(Error::BadQuantize(_))));
    }

    #[test]
    fn quantize_roundtrip_i16_identity() {
        // i16 → f64 → quantize 应恒等。注意 -32768 不在此列：Python peak=abs(x)>32767
        // 会令 abs(-32768)=32768>32767 提前退出，故 -32768 不在合法量化范围。
        for v in [0i16, 1, -1, 100, -100, 32767, 12345, -12345] {
            let x = v as f64;
            assert_eq!(quantize_i16(x).unwrap(), v);
        }
    }

    /// quantize 越界边界对照 Python：peak=abs(x)，peak>32767 即退出。
    /// 六边界：32767.0 合法；32767.4/32767.6 超界退出；-32768.0/-32768.4/-32768.6 超界退出。
    #[test]
    fn quantize_boundary_matches_python() {
        // Python: peak=abs(x); peak>32767 → sys.exit（Err），否则 np.round().astype('<i2')
        // 32767.0：abs=32767 不>32767 → 合法，round(32767.0)=32767
        assert_eq!(quantize_i16(32767.0).unwrap(), 32767);
        // 32767.4 / 32767.6：abs>32767 → Err
        assert!(matches!(quantize_i16(32767.4), Err(Error::BadQuantize(_))));
        assert!(matches!(quantize_i16(32767.6), Err(Error::BadQuantize(_))));
        // -32768.0：abs=32768>32767 → Err（Python 同样退出）
        assert!(matches!(quantize_i16(-32768.0), Err(Error::BadQuantize(_))));
        // -32768.4 / -32768.6：abs>32767 → Err
        assert!(matches!(quantize_i16(-32768.4), Err(Error::BadQuantize(_))));
        assert!(matches!(quantize_i16(-32768.6), Err(Error::BadQuantize(_))));
    }

    /// sha256 纯 std 实现的标准向量验证：空串、"abc"、RFC 6234 跨块填充向量。
    #[test]
    fn sha256_standard_vectors() {
        assert_eq!(
            sha256(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        // RFC 6234 56 字节向量：56 字节数据 + 0x80 后跨块填充，覆盖单/多块填充分支。
        let rfc6234_56 = b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
        assert_eq!(
            sha256(rfc6234_56),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        // RFC 6234 1M 'a' 向量：覆盖多块 + 大输入。经 Python hashlib 核对。
        let one_m = vec![b'a'; 1_000_000];
        assert_eq!(
            sha256(&one_m),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }

    #[test]
    fn error_paths_do_not_panic() {
        assert!(matches!(
            node_dirs(&[0u8; 10]),
            Err(Error::BadNtri(0) | Error::ShortData(_))
        ));
        assert!(matches!(hrir_l_bytes(&[0u8; 4]), Err(Error::ShortData(_))));
        assert!(matches!(hrir_region(&[0u8; 4]), Err(Error::ShortData(_))));
    }

    /// 端到端：对真实 d2.bin（外部真机资产）跑完整校验并逐节点对拍 Python fixture。
    /// 默认 #[ignore]（依赖 _realdevice_evidence 真机资产），用 `cargo test -p spatializer -- --ignored` 运行。
    #[test]
    #[ignore]
    fn d2_bin_end_to_end_matches_python_fixture() {
        let d2_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../_realdevice_evidence/hrir/hrir/d2.bin");
        let d2 = std::fs::read(&d2_path).expect("读取真实 d2.bin 失败");
        assert_eq!(d2.len(), SIZE, "d2.bin 大小不符");
        check(&d2).expect("check() 失败");
        check_hrir_r(&d2).expect("check_hrir_r() 失败");
        assert_eq!(ntri(&d2).unwrap(), NTRI, "ntri 不符");
        let dirs = node_dirs(&d2).expect("node_dirs 失败");
        assert_eq!(dirs.len(), N);
        // 与 Python 从同一 d2.bin 导出的 250 方向 fixture 逐节点比对
        let fixture = include_str!("../tests/data/sofa_node_dirs_d2.txt");
        let lines: Vec<&str> = fixture
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .collect();
        assert_eq!(lines.len(), N);
        let mut diff = 0;
        for (i, line) in lines.iter().enumerate() {
            let mut it = line.split_whitespace();
            let az: i16 = it.next().unwrap().parse().unwrap();
            let el: i16 = it.next().unwrap().parse().unwrap();
            if dirs[i] != (az, el) {
                diff += 1;
            }
        }
        assert_eq!(diff, 0, "node_dirs 与 Python fixture 有 {diff} 个节点不符");
    }
}
