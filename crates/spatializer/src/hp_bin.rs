//! OPLUS 空间音频耳机参数文件（`/odm/etc/spatializer/HP_*.bin`，56280 字节）读取和改写。
//!
//! 纯 std 移植自 `tools/spatializer/hp_bin.py`：固定偏移的 float32 / int32 参数表，
//! 无校验。字段含义来自反汇编与 HP_MUSIC / HP_MOVIE 差异。
//!
//! - [`show`] 逐字段、逐行复刻 Python 的文本输出（含数值格式、对齐、空白）。
//! - [`make`] 生成 6 个试听变体，字节内容与 Python 逐字节一致。

use std::fmt::Write as _;
use std::path::Path;

/// HP bin 固定字节数。
pub const SIZE: usize = 56280;
/// 7.1.4 虚拟音箱表起始偏移。
pub const SPK714: usize = 0x00f0;

/// 字段值类型。
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum FieldType {
    F32,
    I32,
}

/// 一个固定偏移字段。
#[derive(Clone, Copy, Debug)]
pub struct Field {
    pub name: &'static str,
    pub off: usize,
    pub ty: FieldType,
    pub note: &'static str,
}

/// 17 个字段（顺序即 show 输出顺序）。
pub static FIELDS: &[Field] = &[
    Field {
        name: "in_gain",
        off: 0x0000,
        ty: FieldType::F32,
        note: "输入总增益，4096 = 0 dB",
    },
    Field {
        name: "gain_FL",
        off: 0x0008,
        ty: FieldType::F32,
        note: "前左输入增益，16384 = 0 dB（音乐档 +1.5 dB）",
    },
    Field {
        name: "gain_FR",
        off: 0x000c,
        ty: FieldType::F32,
        note: "前右输入增益",
    },
    Field {
        name: "gain_FC",
        off: 0x0010,
        ty: FieldType::F32,
        note: "中置输入增益（音乐档 -1.0 dB）",
    },
    Field {
        name: "hrir_en",
        off: 0x01b4,
        ty: FieldType::F32,
        note: "直达声 HRIR 开关",
    },
    Field {
        name: "brir_en",
        off: 0x01b8,
        ty: FieldType::F32,
        note: "早期反射 BRIR 开关",
    },
    Field {
        name: "brir_wet",
        off: 0x01c0,
        ty: FieldType::F32,
        note: "早期反射湿声增益，16384 = 1.0（音乐 8192，电影 13926）",
    },
    Field {
        name: "fdn_wet",
        off: 0x01dc,
        ty: FieldType::F32,
        note: "后期混响湿声增益（音乐 0.5，电影 0.85）",
    },
    Field {
        name: "fdn_en",
        off: 0x024c,
        ty: FieldType::F32,
        note: "后期混响开关",
    },
    Field {
        name: "fdn_level",
        off: 0x0250,
        ty: FieldType::F32,
        note: "后期混响基准电平 dB",
    },
    Field {
        name: "vocal",
        off: 0x03a4,
        ty: FieldType::F32,
        note: "人声处理开关",
    },
    Field {
        name: "vocal_xtc",
        off: 0x03a8,
        ty: FieldType::F32,
        note: "人声串扰处理开关",
    },
    Field {
        name: "mbdrc",
        off: 0x083c,
        ty: FieldType::F32,
        note: "多段动态压缩开关（未在反汇编里证实）",
    },
    Field {
        name: "hybriddrc",
        off: 0x0fc8,
        ty: FieldType::F32,
        note: "混合压缩/限幅开关（未证实）",
    },
    Field {
        name: "dymeq",
        off: 0x554c,
        ty: FieldType::F32,
        note: "动态 EQ（未证实；原值 2.0）",
    },
    Field {
        name: "syseq2",
        off: 0x8098,
        ty: FieldType::I32,
        note: "后级系统 EQ 开关（未证实；音乐档是 int 1）",
    },
    Field {
        name: "dialog",
        off: 0xc4ac,
        ty: FieldType::F32,
        note: "对白增强开关（电影档开）",
    },
];

/// 12 个虚拟音箱名（顺序即 show 输出顺序）。
pub static SPEAKERS: &[&str] = &[
    "FL", "FR", "FC", "BL", "BR", "SL", "SR", "TFL", "TFR", "TBL", "TBR", "12",
];

/// 变体改动值：`int` 对应 Python `int(v)`，`Float` 对应 `float(v)`。
#[derive(Clone, Copy, Debug)]
pub enum Value {
    Int(i32),
    Float(f64),
}

/// 一个试听变体。`display` 复刻 Python `print(name, changes or '（原样）')`。
#[derive(Clone, Copy, Debug)]
pub struct Variant {
    pub name: &'static str,
    pub changes: &'static [(&'static str, Value)],
    pub display: &'static str,
}

/// 6 个变体（顺序即 Python dict 插入顺序）。
pub static VARIANTS: &[Variant] = &[
    Variant {
        name: "stock",
        changes: &[],
        display: "（原样）",
    },
    Variant {
        name: "flatgain",
        changes: &[
            ("gain_FL", Value::Int(16384)),
            ("gain_FR", Value::Int(16384)),
            ("gain_FC", Value::Int(16384)),
        ],
        display: "{'gain_FL': 16384, 'gain_FR': 16384, 'gain_FC': 16384}",
    },
    Variant {
        name: "lessroom",
        changes: &[
            ("brir_wet", Value::Int(4096)),
            ("fdn_wet", Value::Float(0.2)),
        ],
        display: "{'brir_wet': 4096, 'fdn_wet': 0.2}",
    },
    Variant {
        name: "nolate",
        changes: &[("fdn_en", Value::Int(0))],
        display: "{'fdn_en': 0}",
    },
    Variant {
        name: "clean",
        changes: &[
            ("mbdrc", Value::Int(0)),
            ("hybriddrc", Value::Int(0)),
            ("dymeq", Value::Int(0)),
            ("syseq2", Value::Int(0)),
        ],
        display: "{'mbdrc': 0, 'hybriddrc': 0, 'dymeq': 0, 'syseq2': 0}",
    },
    Variant {
        name: "clean_lessroom",
        changes: &[
            ("mbdrc", Value::Int(0)),
            ("hybriddrc", Value::Int(0)),
            ("dymeq", Value::Int(0)),
            ("syseq2", Value::Int(0)),
            ("brir_wet", Value::Int(4096)),
            ("fdn_wet", Value::Float(0.2)),
            ("gain_FL", Value::Int(16384)),
            ("gain_FR", Value::Int(16384)),
            ("gain_FC", Value::Int(16384)),
        ],
        display: "{'mbdrc': 0, 'hybriddrc': 0, 'dymeq': 0, 'syseq2': 0, 'brir_wet': 4096, 'fdn_wet': 0.2, 'gain_FL': 16384, 'gain_FR': 16384, 'gain_FC': 16384}",
    },
];

/// 本模块错误（纯 std）。
#[derive(Debug)]
pub enum Error {
    BadArgs(String),
    Io(std::io::Error),
    BadSize(usize),
    UnknownField(String),
    ShortData,
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::BadArgs(s) => write!(f, "{}", s),
            Error::Io(e) => write!(f, "{}", e),
            Error::BadSize(n) => write!(f, "大小不对：{}，应为 {}", n, SIZE),
            Error::UnknownField(n) => write!(f, "未知字段：{}", n),
            Error::ShortData => write!(f, "数据长度不足"),
        }
    }
}

impl std::error::Error for Error {}

/// 校验数据长度。
pub fn check_size(d: &[u8]) -> Result<(), Error> {
    if d.len() != SIZE {
        Err(Error::BadSize(d.len()))
    } else {
        Ok(())
    }
}

fn field(name: &str) -> Result<&'static Field, Error> {
    FIELDS
        .iter()
        .find(|f| f.name == name)
        .ok_or_else(|| Error::UnknownField(name.to_string()))
}

fn read_f32(d: &[u8], off: usize) -> Result<f32, Error> {
    let b = d
        .get(off..off + 4)
        .ok_or(Error::ShortData)?
        .try_into()
        .map_err(|_| Error::ShortData)?;
    Ok(f32::from_le_bytes(b))
}

fn read_i32(d: &[u8], off: usize) -> Result<i32, Error> {
    let b = d
        .get(off..off + 4)
        .ok_or(Error::ShortData)?
        .try_into()
        .map_err(|_| Error::ShortData)?;
    Ok(i32::from_le_bytes(b))
}

/// 读取字段并统一按 f64 返回（int32 也转 f64，供 show 的 `:.4f` 用）。
pub fn get(d: &[u8], name: &str) -> Result<f64, Error> {
    let f = field(name)?;
    match f.ty {
        FieldType::F32 => Ok(read_f32(d, f.off)? as f64),
        FieldType::I32 => Ok(read_i32(d, f.off)? as f64),
    }
}

/// 写入字段，语义等同 Python `struct.pack_into('<'+t, d, o, int(v) if t=='i' else float(v))`。
pub fn put(d: &mut [u8], name: &str, v: Value) -> Result<(), Error> {
    let f = field(name)?;
    let bytes = match f.ty {
        FieldType::F32 => {
            let x = match v {
                Value::Int(i) => i as f64,
                Value::Float(x) => x,
            };
            (x as f32).to_le_bytes()
        }
        FieldType::I32 => {
            let x = match v {
                Value::Int(i) => i,
                Value::Float(x) => x as i32,
            };
            x.to_le_bytes()
        }
    };
    let slot = d.get_mut(f.off..f.off + 4).ok_or(Error::ShortData)?;
    slot.copy_from_slice(&bytes);
    Ok(())
}

/// Python `str(float)` 风格：整数值也带 `.0`（Rust f64 Display 会省略）。
fn py_float_str(v: f64) -> String {
    let mut s = format!("{}", v);
    if !s.contains('.')
        && !s.contains('e')
        && !s.contains('E')
        && !s.contains("inf")
        && !s.contains("NaN")
    {
        s.push_str(".0");
    }
    s
}

/// 复刻 Python `show(d)` 的完整文本（末尾带换行）。
pub fn show(d: &[u8]) -> Result<String, Error> {
    let mut s = String::new();
    for f in FIELDS {
        let v = get(d, f.name)?;
        writeln!(s, "{:<10} 0x{:04x} {:>12.4}  {}", f.name, f.off, v, f.note)
            .expect("writing to String is infallible");
    }
    for (k, nm) in SPEAKERS.iter().enumerate() {
        let off = SPK714 + 16 * k;
        let az = read_f32(d, off)? as f64;
        let el = read_f32(d, off + 4)? as f64;
        let dist = read_f32(d, off + 8)? as f64;
        writeln!(
            s,
            "  {:<4} 方位 {:>6.1}  仰角 {:>5.1}  距离 {}",
            nm,
            az,
            el,
            py_float_str(dist)
        )
        .expect("writing to String is infallible");
    }
    Ok(s)
}

/// 复刻 Python `make(d, out)`：创建目录并写出 6 个变体。
///
/// 返回 `(变体名, display)` 列表，供 CLI 逐行打印（等同 `print(name, changes or '（原样）')`）。
pub fn make(d: &[u8], out_dir: &Path) -> Result<Vec<(&'static str, &'static str)>, Error> {
    check_size(d)?;
    std::fs::create_dir_all(out_dir)?;
    let mut printed = Vec::with_capacity(VARIANTS.len());
    for v in VARIANTS {
        let mut buf = d.to_vec();
        for (name, val) in v.changes {
            put(&mut buf, name, *val)?;
        }
        debug_assert_eq!(buf.len(), SIZE);
        let path = out_dir.join(format!("{}.bin", v.name));
        std::fs::write(&path, &buf)?;
        printed.push((v.name, v.display));
    }
    Ok(printed)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 固定种子合成 56280B（LCG + 字段/音箱良性值），与 `_hp_gen_baseline.py` 完全一致。
    fn synthetic() -> Vec<u8> {
        let mut d = vec![0u8; SIZE];
        let mut seed: u32 = 0x1234_5678;
        for slot in d.iter_mut() {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            *slot = (seed >> 16) as u8;
        }
        for (idx, f) in FIELDS.iter().enumerate() {
            let v = (idx + 1) as f64 * 1.25;
            let bytes = match f.ty {
                FieldType::F32 => (v as f32).to_le_bytes(),
                FieldType::I32 => ((idx + 1) as i32).to_le_bytes(),
            };
            d[f.off..f.off + 4].copy_from_slice(&bytes);
        }
        for k in 0..12usize {
            let off = SPK714 + 16 * k;
            let vals: [f32; 4] = [
                (k as f32) * 15.0,
                (k as f32) * 3.5,
                1.0 + (k as f32) * 0.5,
                0.0,
            ];
            for (j, val) in vals.iter().enumerate() {
                d[off + 4 * j..off + 4 * j + 4].copy_from_slice(&val.to_le_bytes());
            }
        }
        d
    }

    /// 纯 std SHA-256（仅测试用），便于固化 Python 基准的 sha256 断言而不引入依赖。
    fn sha256(data: &[u8]) -> String {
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
        let bit_len = (data.len() as u64) * 8;
        let mut msg = data.to_vec();
        msg.push(0x80);
        while msg.len() % 64 != 56 {
            msg.push(0);
        }
        msg.extend_from_slice(&bit_len.to_be_bytes());
        for chunk in msg.chunks(64) {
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
            let (mut a, mut b, mut c, mut d) = (h[0], h[1], h[2], h[3]);
            let (mut e, mut f, mut g, mut hh) = (h[4], h[5], h[6], h[7]);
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
        let mut s = String::with_capacity(64);
        for x in h {
            write!(s, "{:08x}", x).unwrap();
        }
        s
    }

    // 用 concat! 逐行拼接：字符串续行 `\` 会吞掉下一行行首空白，
    // 音箱行前导的两个空格是 show 输出的一部分，必须原样保留。
    const SHOW_BASELINE: &str = concat!(
        "in_gain    0x0000       1.2500  输入总增益，4096 = 0 dB\n",
        "gain_FL    0x0008       2.5000  前左输入增益，16384 = 0 dB（音乐档 +1.5 dB）\n",
        "gain_FR    0x000c       3.7500  前右输入增益\n",
        "gain_FC    0x0010       5.0000  中置输入增益（音乐档 -1.0 dB）\n",
        "hrir_en    0x01b4       6.2500  直达声 HRIR 开关\n",
        "brir_en    0x01b8       7.5000  早期反射 BRIR 开关\n",
        "brir_wet   0x01c0       8.7500  早期反射湿声增益，16384 = 1.0（音乐 8192，电影 13926）\n",
        "fdn_wet    0x01dc      10.0000  后期混响湿声增益（音乐 0.5，电影 0.85）\n",
        "fdn_en     0x024c      11.2500  后期混响开关\n",
        "fdn_level  0x0250      12.5000  后期混响基准电平 dB\n",
        "vocal      0x03a4      13.7500  人声处理开关\n",
        "vocal_xtc  0x03a8      15.0000  人声串扰处理开关\n",
        "mbdrc      0x083c      16.2500  多段动态压缩开关（未在反汇编里证实）\n",
        "hybriddrc  0x0fc8      17.5000  混合压缩/限幅开关（未证实）\n",
        "dymeq      0x554c      18.7500  动态 EQ（未证实；原值 2.0）\n",
        "syseq2     0x8098      16.0000  后级系统 EQ 开关（未证实；音乐档是 int 1）\n",
        "dialog     0xc4ac      21.2500  对白增强开关（电影档开）\n",
        "  FL   方位    0.0  仰角   0.0  距离 1.0\n",
        "  FR   方位   15.0  仰角   3.5  距离 1.5\n",
        "  FC   方位   30.0  仰角   7.0  距离 2.0\n",
        "  BL   方位   45.0  仰角  10.5  距离 2.5\n",
        "  BR   方位   60.0  仰角  14.0  距离 3.0\n",
        "  SL   方位   75.0  仰角  17.5  距离 3.5\n",
        "  SR   方位   90.0  仰角  21.0  距离 4.0\n",
        "  TFL  方位  105.0  仰角  24.5  距离 4.5\n",
        "  TFR  方位  120.0  仰角  28.0  距离 5.0\n",
        "  TBL  方位  135.0  仰角  31.5  距离 5.5\n",
        "  TBR  方位  150.0  仰角  35.0  距离 6.0\n",
        "  12   方位  165.0  仰角  38.5  距离 6.5\n",
    );

    #[test]
    fn synthetic_fixture_matches_python_sha() {
        assert_eq!(
            sha256(&synthetic()),
            "fe6722f83227a66630998c3800b9aa3fe95eae6fdb5f1dc911fdeeb26b5e8131"
        );
    }

    #[test]
    fn show_is_byte_identical_to_python() {
        let got = show(&synthetic()).unwrap();
        assert_eq!(got, SHOW_BASELINE, "show 文本与 Python 基准不一致");
    }

    #[test]
    fn make_variants_are_byte_identical_to_python() {
        let expected: &[(&str, &str)] = &[
            (
                "stock",
                "fe6722f83227a66630998c3800b9aa3fe95eae6fdb5f1dc911fdeeb26b5e8131",
            ),
            (
                "flatgain",
                "15697a442ecb73f99ca472d15df01ee84197bae55d0a5193bfcc72763c7a7010",
            ),
            (
                "lessroom",
                "8453e1b9cf0d4ec2207a755fd67075cbc0ed957ae655996ca83a8c6a2bffe30a",
            ),
            (
                "nolate",
                "9224600255ce6781b6acc2522e17588e05ed2d9e9ff2c88a5fda0f0079105021",
            ),
            (
                "clean",
                "53432587122fd42d86b4b9d65c8fc6ba05bcf4849c2636cb142368e1fb5e7a3b",
            ),
            (
                "clean_lessroom",
                "7623bb62cef1f354dd77c0229cde6d1528e98c37ce79efa3d63c8f9d9ca96abb",
            ),
        ];
        let d = synthetic();
        let tmp = std::env::temp_dir().join(format!("hp_bin_test_{}_{}", std::process::id(), 42));
        let printed = make(&d, &tmp).unwrap();
        assert_eq!(printed.len(), 6);
        for (name, sha) in expected {
            let path = tmp.join(format!("{}.bin", name));
            let bytes = std::fs::read(&path).unwrap();
            assert_eq!(bytes.len(), SIZE);
            assert_eq!(sha256(&bytes), *sha, "变体 {} 字节与 Python 不一致", name);
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn error_paths_do_not_panic() {
        assert!(matches!(check_size(&[0u8; 10]), Err(Error::BadSize(10))));
        assert!(matches!(
            get(&[0u8; 4], "nope"),
            Err(Error::UnknownField(_))
        ));
        assert!(matches!(get(&[0u8; 2], "in_gain"), Err(Error::ShortData)));
        // dialog 偏移 0xc4ac+4 超出 4 字节缓冲，触发 ShortData；
        // in_gain 偏移 0 在 4 字节内会成功，不能用来测越界。
        let mut small = vec![0u8; 4];
        assert!(matches!(
            put(&mut small, "dialog", Value::Int(1)),
            Err(Error::ShortData)
        ));
    }

    #[test]
    fn py_float_str_keeps_dot_zero() {
        assert_eq!(py_float_str(1.0), "1.0");
        assert_eq!(py_float_str(1.5), "1.5");
        assert_eq!(py_float_str(0.0), "0.0");
        assert_eq!(py_float_str(6.5), "6.5");
    }
}
