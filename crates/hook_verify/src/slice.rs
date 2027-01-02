//! A 段检查的字节来源抽象。
//!
//! A 段的 29 项检查要读 Dolby 私有库 `libcodec2_soft_ac4dec_dolby.so` 的少量字节。
//! 整库（3.6 MB 私有资产）不能入库，所以 [`SlicedBytes`] 只带「A 段断言真正读到的
//! 字节窗口」，让没有私有库的环境（CI）也能**真跑** A 段，而不是静默跳过。
//!
//! 切片刻意保留「读不到即失败」的语义：没覆盖到的偏移读出来是 `None`，
//! 对应检查项直接判失败（红灯），不会像缺 fixture 就 `return` 那样绿色空跑。

use std::collections::BTreeMap;

/// 字节来源：整库或切片。
pub trait ByteSource {
    /// 底层对象的名义大小（整库 = 文件长度；切片 = 原库长度）。
    fn size(&self) -> u64;

    /// 读一个字节；偏移未被覆盖返回 `None`。
    fn byte(&self, off: u64) -> Option<u8>;

    /// 读小端 4 字节字。
    fn word(&self, off: u64) -> Option<u32> {
        let mut buf = [0u8; 4];
        for (i, b) in buf.iter_mut().enumerate() {
            *b = self.byte(off + i as u64)?;
        }
        Some(u32::from_le_bytes(buf))
    }

    /// 读一段字节；任一字节未覆盖返回 `None`。
    fn bytes(&self, off: u64, len: usize) -> Option<Vec<u8>> {
        let mut out = Vec::with_capacity(len);
        for i in 0..len as u64 {
            out.push(self.byte(off + i)?);
        }
        Some(out)
    }

    /// 与 `other` 的差异地址集合（4 字节对齐，升序），**排除**补丁代码区
    /// `[region_start, region_end)` —— 与 Python `run_hook_ac4.py` 的
    /// 「改动只在这些位置」口径一致。
    fn diff_addresses_outside(
        &self,
        other: &dyn ByteSource,
        region_start: u64,
        region_end: u64,
    ) -> Vec<u64>;
}

/// 整库来源：直接读一整块字节。
pub struct WholeBytes<'a> {
    data: &'a [u8],
}

impl<'a> WholeBytes<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data }
    }
}

impl ByteSource for WholeBytes<'_> {
    fn size(&self) -> u64 {
        self.data.len() as u64
    }

    fn byte(&self, off: u64) -> Option<u8> {
        self.data.get(off as usize).copied()
    }

    fn diff_addresses_outside(
        &self,
        other: &dyn ByteSource,
        region_start: u64,
        region_end: u64,
    ) -> Vec<u64> {
        let n = self.size().min(other.size());
        let mut out = std::collections::BTreeSet::new();
        for a in 0..n {
            if self.byte(a) != other.byte(a) {
                let w = a & !3;
                if !(w >= region_start && w < region_end) {
                    out.insert(w);
                }
            }
        }
        out.into_iter().collect()
    }
}

/// 切片里哪一侧：打过补丁的库，还是原库。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Lib,
    Orig,
}

/// 切片 fixture：窗口字节 + 记录的差异地址集合。
///
/// 格式（由 `tools/gen_integrity_fixture.py` 生成）：
///
/// ```text
/// lib-size <bytes>
/// orig-size <bytes>
/// lib-sha256 <hex>
/// orig-sha256 <hex>
/// hook-sha256 <hex>
/// hook-size <bytes>
/// diff 0x<addr>            # 真库全文件差异地址（补丁代码区外），4 字节对齐，升序
/// hook <len> <hex>          # 内嵌的 HOOK 字节（hook_ac4.bin 记录值）
/// window 0x<off> <len> <lib-hex> <orig-hex>
/// ```
pub struct SlicedBytes {
    size: u64,
    lib_windows: BTreeMap<u64, Vec<u8>>,
    orig_windows: BTreeMap<u64, Vec<u8>>,
    diff: Vec<u64>,
    hook: Vec<u8>,
}

impl SlicedBytes {
    /// 解析 fixture 文本；格式错、窗口自相矛盾时返回 `Err`。
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut size: Option<u64> = None;
        let mut lib_windows: BTreeMap<u64, Vec<u8>> = BTreeMap::new();
        let mut orig_windows: BTreeMap<u64, Vec<u8>> = BTreeMap::new();
        let mut diff: Vec<u64> = Vec::new();
        let mut hook: Vec<u8> = Vec::new();
        for (lineno, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut it = line.split_whitespace();
            let tag = it.next().unwrap_or("");
            match tag {
                "lib-size" | "orig-size" => {
                    let v = it.next().unwrap_or("").parse::<u64>().map_err(|e| {
                        format!("第 {} 行 {tag} 解析失败: {e}", lineno + 1)
                    })?;
                    size = Some(v);
                }
                "diff" => {
                    let v = it.next().unwrap_or("");
                    let a = u64::from_str_radix(v.trim_start_matches("0x"), 16)
                        .map_err(|e| format!("第 {} 行 diff 解析失败: {e}", lineno + 1))?;
                    if diff.contains(&a) {
                        return Err(format!("第 {} 行 diff 地址重复: 0x{a:x}", lineno + 1));
                    }
                    diff.push(a);
                }
                "hook" => {
                    let len_s = it.next().unwrap_or("");
                    let hex_s = it.next().unwrap_or("");
                    let len = len_s
                        .parse::<usize>()
                        .map_err(|e| format!("第 {} 行 hook 长度解析失败: {e}", lineno + 1))?;
                    let bytes = unhex(hex_s)
                        .map_err(|e| format!("第 {} 行 hook 十六进制解析失败: {e}", lineno + 1))?;
                    if bytes.len() != len {
                        return Err(format!(
                            "第 {} 行 hook 长度不符：声明 {len}，实际 {} 字节",
                            lineno + 1,
                            bytes.len()
                        ));
                    }
                    hook = bytes;
                }
                "window" => {
                    let off_s = it.next().unwrap_or("");
                    let len_s = it.next().unwrap_or("");
                    let lib_hex = it.next().unwrap_or("");
                    let orig_hex = it.next().unwrap_or("");
                    let off = u64::from_str_radix(off_s.trim_start_matches("0x"), 16).map_err(|e| {
                        format!("第 {} 行 window 偏移解析失败: {e}", lineno + 1)
                    })?;
                    let len = len_s
                        .parse::<usize>()
                        .map_err(|e| format!("第 {} 行 window 长度解析失败: {e}", lineno + 1))?;
                    let lib = unhex(lib_hex).map_err(|e| {
                        format!("第 {} 行 window LIB 十六进制解析失败: {e}", lineno + 1)
                    })?;
                    let orig = unhex(orig_hex).map_err(|e| {
                        format!("第 {} 行 window ORIG 十六进制解析失败: {e}", lineno + 1)
                    })?;
                    if lib.len() != len || orig.len() != len {
                        return Err(format!(
                            "第 {} 行 window 长度不符：声明 {len}，LIB {} 字节，ORIG {} 字节",
                            lineno + 1,
                            lib.len(),
                            orig.len()
                        ));
                    }
                    if lib_windows.contains_key(&off) {
                        return Err(format!("第 {} 行 window 偏移重复: 0x{off:x}", lineno + 1));
                    }
                    lib_windows.insert(off, lib);
                    orig_windows.insert(off, orig);
                }
                _ => {}
            }
        }
        let size = size.ok_or_else(|| "fixture 缺少 lib-size 行".to_string())?;
        if lib_windows.is_empty() {
            return Err("fixture 没有任何 window 行".to_string());
        }
        if diff.is_empty() {
            return Err("fixture 没有任何 diff 行".to_string());
        }
        if hook.is_empty() {
            return Err("fixture 没有内嵌 HOOK 字节".to_string());
        }
        let me = Self {
            size,
            lib_windows,
            orig_windows,
            diff,
            hook,
        };
        me.validate()?;
        Ok(me)
    }

    /// 自洽检查：
    /// 1. 窗口内 LIB≠ORIG 的地址集合必须恰好等于记录的差异集合；
    /// 2. 每个记录的差异地址都必须被某个窗口覆盖。
    fn validate(&self) -> Result<(), String> {
        let mut observed = std::collections::BTreeSet::new();
        for (off, lib) in &self.lib_windows {
            let orig = self
                .orig_windows
                .get(off)
                .ok_or_else(|| format!("fixture 缺少 0x{off:x} 的 ORIG 窗口"))?;
            for (i, (a, b)) in lib.iter().zip(orig.iter()).enumerate() {
                if a != b {
                    observed.insert((off + i as u64) & !3);
                }
            }
        }
        let recorded: std::collections::BTreeSet<u64> = self.diff.iter().copied().collect();
        if recorded != observed {
            let extra: Vec<String> = recorded
                .difference(&observed)
                .map(|a| format!("0x{a:x}"))
                .collect();
            let missing: Vec<String> = observed
                .difference(&recorded)
                .map(|a| format!("0x{a:x}"))
                .collect();
            return Err(format!(
                "fixture 自洽检查失败：记录了窗口里没有的差异 {extra:?}；窗口里存在未记录的差异 {missing:?}"
            ));
        }
        let covered: Vec<(u64, u64)> = self
            .lib_windows
            .iter()
            .map(|(s, d)| (*s, *s + d.len() as u64))
            .collect();
        for a in &self.diff {
            if !covered.iter().any(|(s, e)| *a >= *s && *a < *e) {
                return Err(format!(
                    "fixture 自洽检查失败：记录的差异地址 0x{a:x} 没有对应字节窗口"
                ));
            }
        }
        Ok(())
    }

    /// 差异地址集合（生成时记录的全文件差异，补丁代码区外）。
    pub fn diff_addresses(&self) -> &[u64] {
        &self.diff
    }

    /// 取某一侧的字节来源视图。
    pub fn source(&self, side: Side) -> SlicedSource<'_> {
        SlicedSource {
            fixture: self,
            side,
        }
    }

    /// fixture 内嵌的 HOOK 字节（`hook_ac4.bin` 的记录值）。
    ///
    /// 内嵌而不是读仓库 `patch/out/hook_ac4.bin`，是为了让 A 段门禁与 CI 的
    /// `build_hook.sh` 重建产物解耦：门禁验证的是「真机上打过补丁的那份 HOOK」，
    /// 不受 CI 重新编译产生的字节漂移影响。
    pub fn hook(&self) -> &[u8] {
        &self.hook
    }
}

/// 切片的一侧（LIB 或 ORIG）视图。
pub struct SlicedSource<'a> {
    fixture: &'a SlicedBytes,
    side: Side,
}

impl SlicedSource<'_> {
    fn windows(&self) -> &BTreeMap<u64, Vec<u8>> {
        match self.side {
            Side::Lib => &self.fixture.lib_windows,
            Side::Orig => &self.fixture.orig_windows,
        }
    }
}

impl ByteSource for SlicedSource<'_> {
    fn size(&self) -> u64 {
        self.fixture.size
    }

    fn byte(&self, off: u64) -> Option<u8> {
        for (start, data) in self.windows() {
            if off < *start {
                continue;
            }
            let idx = (off - start) as usize;
            if idx < data.len() {
                return Some(data[idx]);
            }
        }
        None
    }

    fn diff_addresses_outside(
        &self,
        _other: &dyn ByteSource,
        region_start: u64,
        region_end: u64,
    ) -> Vec<u64> {
        self.fixture
            .diff
            .iter()
            .copied()
            .filter(|a| !(*a >= region_start && *a < region_end))
            .collect()
    }
}

/// 十六进制字符串 → 字节；奇数长度或非法字符返回 `Err`。
fn unhex(s: &str) -> Result<Vec<u8>, String> {
    if s.len() % 2 != 0 {
        return Err(format!("十六进制长度是奇数: {s:?}"));
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    let bytes = s.as_bytes();
    for pair in bytes.chunks(2) {
        let hi = (pair[0] as char)
            .to_digit(16)
            .ok_or_else(|| format!("非法十六进制字符: {}", pair[0] as char))?;
        let lo = (pair[1] as char)
            .to_digit(16)
            .ok_or_else(|| format!("非法十六进制字符: {}", pair[1] as char))?;
        out.push(((hi << 4) | lo) as u8);
    }
    Ok(out)
}
