//! AArch64 解释器内核（2G-1）。
//!
//! 对应原脚本 `patch/a64sim.py` 的 `Cpu` 类 + `run()`，只迁解释器语义，不迁
//! `load()` 的 NDK llvm-objcopy/llvm-objdump 反汇编前端。输入是已经解码好的
//! `{地址: (助记符, 参数文本)}` 指令流，输出是寄存器/栈/稀疏内存/标志位/步数快照。
//!
//! 纯 std，无新依赖。所有中间算术用 `u128` 承载 Python 任意精度语义，落盘时
//! 再按位宽截断；未实现指令返回 `Err`，不 panic。

use std::collections::{BTreeSet, HashMap};
use std::fmt;

/// `patch/a64sim.py` 的 RET 哨兵地址：执行流到此结束。
pub const RET: u64 = 0xEEEE;
/// 64 位全 1 掩码（u128 承载，便于与 w=32 共用一套运算）。
pub const M64: u128 = u64::MAX as u128;

/// 反汇编后的指令流：地址 -> (助记符, 参数文本)。
pub type Code = HashMap<u64, (String, String)>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SimError {
    TooManySteps,
    OutsideCode(u64),
    Unimplemented { pc: u64, op: String, ar: String },
    StackMisaligned,
    BadAddress(String),
    BadInstruction(String),
}

impl fmt::Display for SimError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManySteps => write!(f, "跑太久"),
            Self::OutsideCode(pc) => write!(f, "跑到了代码外面 {:x}", pc),
            Self::Unimplemented { pc, op, ar } => {
                write!(f, "没实现的指令 {:x}: {} {}", pc, op, ar)
            }
            Self::StackMisaligned => write!(f, "调用时栈没对齐"),
            Self::BadAddress(t) => write!(f, "看不懂的地址 {}", t),
            Self::BadInstruction(t) => write!(f, "看不懂的指令 {}", t),
        }
    }
}

impl std::error::Error for SimError {}

pub type Result<T> = std::result::Result<T, SimError>;

/// Python `int(t, 0)`：支持 `#` 前缀、正负号、0x/0b/0o 与十进制。
/// 负数按 u128 二补码表示，使后续 `& mask` / 加法低位与 Python 一致。
fn imm(t: &str) -> Result<u128> {
    let s = t.trim();
    let s = s.strip_prefix('#').unwrap_or(s);
    let (neg, body) = if let Some(b) = s.strip_prefix('-') {
        (true, b)
    } else if let Some(b) = s.strip_prefix('+') {
        (false, b)
    } else {
        (false, s)
    };
    let (radix, digits) =
        if let Some(b) = body.strip_prefix("0x").or_else(|| body.strip_prefix("0X")) {
            (16u32, b)
        } else if let Some(b) = body.strip_prefix("0b").or_else(|| body.strip_prefix("0B")) {
            (2u32, b)
        } else if let Some(b) = body.strip_prefix("0o").or_else(|| body.strip_prefix("0O")) {
            (8u32, b)
        } else {
            (10u32, body)
        };
    let val =
        u128::from_str_radix(digits, radix).map_err(|_| SimError::BadInstruction(t.to_string()))?;
    Ok(if neg { val.wrapping_neg() } else { val })
}

fn parse_u64(t: &str) -> Result<u64> {
    Ok((imm(t)? & M64) as u64)
}

/// Python `re.split(r',\s*(?![^\[]*\])', ar)`：只在方括号外切逗号。
fn split_operands(ar: &str) -> Vec<String> {
    if ar.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut cur = String::new();
    for ch in ar.chars() {
        match ch {
            '[' => {
                depth += 1;
                cur.push(ch);
            }
            ']' => {
                depth -= 1;
                cur.push(ch);
            }
            ',' if depth == 0 => {
                out.push(cur.trim().to_string());
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    out.push(cur.trim().to_string());
    out
}

/// 匹配 Python `^(x|w)(\d+|zr)$|^w?sp$`。
fn is_reg(s: &str) -> bool {
    if matches!(s, "sp" | "wsp" | "xzr" | "wzr") {
        return true;
    }
    let b = s.as_bytes();
    (b.len() >= 2 && (b[0] == b'x' || b[0] == b'w')) && b[1..].iter().all(u8::is_ascii_digit)
}

fn wmask(w: u32) -> u128 {
    if w == 64 {
        u64::MAX as u128
    } else {
        (1u128 << w) - 1
    }
}

fn s64(v: u64) -> i64 {
    v as i64
}

/// 解释器状态：31 个 X 寄存器、SP、NZCV、稀疏内存、步数与访问过的 PC。
pub struct Cpu {
    pub code: Code,
    /// 库函数替身：地址 -> 返回值（None 对应 Python 里返回 None 的 stub）。
    pub stubs: HashMap<u64, Option<u64>>,
    /// 带副作用的闭包替身：地址 -> 闭包(cpu) -> 返回值（None 对应 Python 里返回 None 的 stub）。
    /// 供 B 段功能执行路径使用：闭包可读写 cpu 状态（寄存器、内存、调用记录）并返回值，
    /// 与 Python `a64sim.py` 的 `s.stubs[target](s)` 语义一致。A 段/load_parity 不使用。
    pub closures: HashMap<u64, Box<dyn FnMut(&mut Cpu) -> Option<u64>>>,
    pub x: [u64; 31],
    pub sp: u64,
    pub mem: HashMap<u64, u8>,
    pub steps: u64,
    pub n: u8,
    pub z: u8,
    pub c: u8,
    pub v: u8,
    pub seen: BTreeSet<u64>,
}

impl Cpu {
    pub fn new(code: Code, stubs: HashMap<u64, Option<u64>>) -> Self {
        Self {
            code,
            stubs,
            closures: HashMap::new(),
            x: {
                let mut a = [0u64; 31];
                for (i, slot) in a.iter_mut().enumerate() {
                    *slot = 0xdead0000u64 + i as u64;
                }
                a
            },
            sp: 0x7fff0000,
            mem: HashMap::new(),
            steps: 0,
            n: 0,
            z: 0,
            c: 0,
            v: 0,
            seen: BTreeSet::new(),
        }
    }

    /// 注册一个带副作用的闭包替身（地址 -> 闭包）。与 Python `a64sim.py` 的
    /// `s.stubs[addr] = fn(c)` 等价：闭包可读写 cpu 状态并返回值。
    pub fn set_closure(&mut self, addr: u64, f: Box<dyn FnMut(&mut Cpu) -> Option<u64>>) {
        self.closures.insert(addr, f);
    }

    pub fn rd(&self, a: u64, n: u32) -> u64 {
        let mut val = 0u64;
        for i in 0..n {
            val |= (self
                .mem
                .get(&(a.wrapping_add(i as u64)))
                .copied()
                .unwrap_or(0) as u64)
                << (8 * i);
        }
        val
    }

    pub fn wr(&mut self, a: u64, val: u64, n: u32) {
        let mask = if n >= 8 {
            u64::MAX
        } else {
            (1u64 << (8 * n)) - 1
        };
        for (i, byte) in (val & mask)
            .to_le_bytes()
            .into_iter()
            .enumerate()
            .take(n as usize)
        {
            self.mem.insert(a.wrapping_add(i as u64), byte);
        }
    }

    pub fn put(&mut self, a: u64, data: &[u8]) {
        for (i, b) in data.iter().enumerate() {
            self.mem.insert(a.wrapping_add(i as u64), *b);
        }
    }

    pub fn cstr(&self, mut a: u64) -> String {
        let mut out = Vec::new();
        while self.mem.get(&a).copied().unwrap_or(0) != 0 {
            out.push(self.mem[&a]);
            a = a.wrapping_add(1);
        }
        out.into_iter().map(char::from).collect()
    }

    pub fn g(&self, r: &str) -> u64 {
        match r {
            "xzr" | "wzr" => 0,
            "sp" | "wsp" => self.sp,
            _ => {
                let idx = r[1..].parse::<usize>().unwrap_or(0);
                let val = self.x.get(idx).copied().unwrap_or(0);
                if r.starts_with('x') {
                    val
                } else {
                    val & 0xffff_ffff
                }
            }
        }
    }

    pub fn p(&mut self, r: &str, val: u128) {
        match r {
            "xzr" | "wzr" => {}
            "sp" => self.sp = (val & M64) as u64,
            _ => {
                let idx = r[1..].parse::<usize>().unwrap_or(0);
                if idx >= 31 {
                    return;
                }
                let mask = if r.starts_with('x') {
                    M64
                } else {
                    0xffff_ffffu128
                };
                self.x[idx] = (val & mask) as u64;
            }
        }
    }

    pub fn width(r: &str) -> u32 {
        if r.starts_with('x') || r == "sp" {
            64
        } else {
            32
        }
    }

    /// 返回 (有效地址, 写回寄存器与其新值)。`post` 是 post-index 的立即数文本。
    pub fn addr(&self, t: &str, post: Option<&str>) -> Result<(u64, Option<(String, u64)>)> {
        let s = t.trim();
        let (inner, wb) = if let Some(x) = s.strip_suffix("]!") {
            (x, true)
        } else if let Some(x) = s.strip_suffix(']') {
            (x, false)
        } else {
            return Err(SimError::BadAddress(t.to_string()));
        };
        let inner = inner
            .strip_prefix('[')
            .ok_or_else(|| SimError::BadAddress(t.to_string()))?;
        let parts = split_operands(inner);
        let base_reg = parts
            .first()
            .ok_or_else(|| SimError::BadAddress(t.to_string()))?
            .clone();
        let base = self.g(&base_reg);
        let mut off = 0u128;
        if parts.len() >= 2 {
            let o = &parts[1];
            if o.starts_with('#') {
                off = imm(o)?;
            } else {
                let mut val = self.g(o) as u128;
                if parts.len() >= 3 {
                    let spec: Vec<&str> = parts[2].split_whitespace().collect();
                    let k = spec.first().copied().unwrap_or("");
                    let n = if let Some(x) = spec.get(1) {
                        imm(x)?
                    } else {
                        0
                    };
                    if k == "sxtw" {
                        val = (val as u32 as i32 as i64) as i128 as u128;
                    }
                    off = val.wrapping_shl(n.min(127) as u32);
                } else {
                    off = val;
                }
            }
        }
        if let Some(pstr) = post {
            let newbase = (base as u128).wrapping_add(imm(pstr)?);
            return Ok((base & M64 as u64, Some((base_reg, (newbase & M64) as u64))));
        }
        let a = ((base as u128).wrapping_add(off) & M64) as u64;
        let wb = if wb { Some((base_reg, a)) } else { None };
        Ok((a, wb))
    }

    pub fn setflags(&mut self, a: u128, b: u128, r: u128, w: u32, sub: bool) {
        let mask = wmask(w);
        let r = r & mask;
        self.n = ((r >> (w - 1)) & 1) as u8;
        self.z = u8::from(r == 0);
        if sub {
            self.c = u8::from((a & mask) >= (b & mask));
            self.v = ((((a ^ b) & (a ^ r)) >> (w - 1)) & 1) as u8;
        } else {
            self.c = u8::from((a & mask) + (b & mask) > mask);
            self.v = (((!(a ^ b) & (a ^ r)) >> (w - 1)) & 1) as u8;
        }
    }

    pub fn cond(&self, code: &str) -> bool {
        match code {
            "eq" => self.z == 1,
            "ne" => self.z == 0,
            "hs" | "cs" => self.c == 1,
            "lo" | "cc" => self.c == 0,
            "mi" => self.n == 1,
            "pl" => self.n == 0,
            "hi" => self.c == 1 && self.z == 0,
            "ls" => self.c == 0 || self.z == 1,
            "ge" => self.n == self.v,
            "lt" => self.n != self.v,
            "gt" => self.z == 0 && self.n == self.v,
            "le" => self.z == 1 || self.n != self.v,
            "al" => true,
            _ => false,
        }
    }

    /// 第 i 个操作数（立即数或寄存器，可带移位/扩展）。
    pub fn operand2(&self, a: &[String], i: usize, w: u32) -> Result<u128> {
        let mask = wmask(w);
        if a.get(i).map(|s| s.starts_with('#')).unwrap_or(false) {
            let mut val = imm(&a[i])?;
            if a.len() > i + 1 {
                let toks: Vec<&str> = a[i + 1].split_whitespace().collect();
                if toks.first().copied() != Some("lsl") {
                    return Err(SimError::BadInstruction(a[i + 1].clone()));
                }
                let n = imm(toks
                    .get(1)
                    .ok_or_else(|| SimError::BadInstruction(a[i + 1].clone()))?)?;
                val = val.wrapping_shl(n.min(127) as u32);
            }
            return Ok(val);
        }
        let reg = a
            .get(i)
            .ok_or_else(|| SimError::BadInstruction(format!("缺少操作数 {}", i)))?;
        let mut val = self.g(reg) as u128;
        if a.len() > i + 1 {
            let toks: Vec<&str> = a[i + 1].split_whitespace().collect();
            let k = toks.first().copied().unwrap_or("");
            let n = if let Some(x) = toks.get(1) {
                imm(x)?
            } else {
                0
            };
            match k {
                "lsl" => val = val.wrapping_shl(n.min(127) as u32) & mask,
                "lsr" => val = if n >= 128 { 0 } else { val >> n },
                "asr" => {
                    let sh = 64 - w;
                    let shifted = val.wrapping_shl(sh) as u64;
                    let total = (sh as u64).saturating_add(n.min(127) as u64).min(127);
                    val = ((s64(shifted) >> total) as i128 as u128) & mask;
                }
                "uxtw" => val = (val & 0xffff_ffff).wrapping_shl(n.min(127) as u32),
                "uxtb" => val = (val & 0xff).wrapping_shl(n.min(127) as u32),
                "uxth" => val = (val & 0xffff).wrapping_shl(n.min(127) as u32),
                "sxtw" => {
                    val = ((val as u32 as i32 as i64) as i128 as u128)
                        .wrapping_shl(n.min(127) as u32);
                }
                _ => return Err(SimError::BadInstruction(format!("没实现的移位 {}", k))),
            }
        }
        Ok(val)
    }

    fn call(&mut self, target: u64, ret: u64) -> Result<u64> {
        let is_stub = self.stubs.contains_key(&target) || self.closures.contains_key(&target);
        if is_stub {
            if self.sp % 16 != 0 {
                return Err(SimError::StackMisaligned);
            }
            // 闭包替身：取出、调用（可读写 cpu 状态）、放回，避免与 self 双重借用。
            let r = match self.closures.remove(&target) {
                Some(mut f) => {
                    let rv = f(self);
                    self.closures.insert(target, f);
                    rv
                }
                None => self.stubs.get(&target).copied().flatten(),
            };
            let r = r.unwrap_or(0xbad1);
            for (i, slot) in self.x.iter_mut().enumerate().take(19) {
                *slot = 0xbad0_0000u64 + i as u64;
            }
            self.x[0] = r & M64 as u64;
            self.n = 1;
            self.z = 0;
            self.c = 1;
            self.v = 1;
            Ok(ret)
        } else {
            self.x[30] = ret;
            Ok(target)
        }
    }

    fn tail_call(&mut self, pc: u64) -> Result<u64> {
        // 闭包替身优先：取出、调用、放回，复刻 Python `s.stubs[pc](s)` 的副作用语义。
        let r = match self.closures.remove(&pc) {
            Some(mut f) => {
                let rv = f(self);
                self.closures.insert(pc, f);
                rv
            }
            None => self.stubs.get(&pc).copied().flatten(),
        };
        for (i, slot) in self.x.iter_mut().enumerate().take(19) {
            *slot = 0xbad0_0000u64 + i as u64;
        }
        self.x[0] = r.unwrap_or(0xbad1) & M64 as u64;
        Ok(self.x[30])
    }

    /// 从 `start` 跑到 RET 哨兵，返回终止时的 PC（恒为 RET）。
    pub fn run(&mut self, start: u64) -> Result<u64> {
        self.x[30] = RET;
        let mut pc = start;
        while pc != RET {
            self.steps += 1;
            if self.steps >= 200_000 {
                return Err(SimError::TooManySteps);
            }
            if self.stubs.contains_key(&pc) || self.closures.contains_key(&pc) {
                pc = self.tail_call(pc)?;
                continue;
            }
            let (op, ar) = self
                .code
                .get(&pc)
                .cloned()
                .ok_or(SimError::OutsideCode(pc))?;
            self.seen.insert(pc);
            let a = split_operands(&ar);
            let mut nx = pc.wrapping_add(4);
            let w = if a.first().map(|s| is_reg(s)).unwrap_or(false) {
                Self::width(&a[0])
            } else {
                64
            };
            let mask = wmask(w);

            match op.as_str() {
                "add" | "sub" | "adds" | "subs" => {
                    let x = self.g(&a[1]) as u128;
                    let val = self.operand2(&a, 2, w)?;
                    let r = if op.starts_with("add") {
                        x.wrapping_add(val)
                    } else {
                        x.wrapping_sub(val)
                    };
                    if op.ends_with('s') {
                        self.setflags(x, val, r, w, op.starts_with("sub"));
                    }
                    self.p(&a[0], r & mask);
                }
                "orr" | "and" | "eor" | "ands" | "bic" | "bics" => {
                    let x = self.g(&a[1]) as u128;
                    let val = self.operand2(&a, 2, w)?;
                    let r = match op.as_str() {
                        "orr" => x | val,
                        "and" | "ands" => x & val,
                        "eor" => x ^ val,
                        "bic" | "bics" => x & (!val & mask),
                        _ => unreachable!(),
                    } & mask;
                    if matches!(op.as_str(), "ands" | "bics") {
                        self.n = ((r >> (w - 1)) & 1) as u8;
                        self.z = u8::from(r == 0);
                        self.c = 0;
                        self.v = 0;
                    }
                    self.p(&a[0], r);
                }
                "mov" => {
                    let val = if a[1].starts_with('#') {
                        imm(&a[1])?
                    } else {
                        self.g(&a[1]) as u128
                    };
                    self.p(&a[0], val & mask);
                }
                "movz" | "movn" => {
                    let val = self.operand2(&a, 1, w)?;
                    let val = if op == "movn" { !val } else { val };
                    self.p(&a[0], val & mask);
                }
                "movk" => {
                    let k = if a.len() > 2 {
                        let toks: Vec<&str> = a[2].split_whitespace().collect();
                        imm(toks
                            .get(1)
                            .ok_or_else(|| SimError::BadInstruction(a[2].clone()))?)?
                    } else {
                        0
                    };
                    let val = (self.g(&a[0]) as u128
                        & !(0xffffu128.wrapping_shl(k.min(127) as u32)))
                        | imm(&a[1])?.wrapping_shl(k.min(127) as u32);
                    self.p(&a[0], val & mask);
                }
                "lsl" | "lslv" | "lsr" | "lsrv" | "asr" | "asrv" => {
                    let n = (if a[2].starts_with('#') {
                        imm(&a[2])?
                    } else {
                        self.g(&a[2]) as u128
                    }) % w as u128;
                    let val = self.g(&a[1]) as u128;
                    let r = if op.starts_with("lsl") {
                        val.wrapping_shl(n as u32)
                    } else if op.starts_with("lsr") {
                        val >> n
                    } else {
                        let sh = 64 - w;
                        let shifted = val.wrapping_shl(sh) as u64;
                        let total = (sh as u64).saturating_add(n as u64).min(127);
                        (s64(shifted) >> total) as i128 as u128
                    };
                    self.p(&a[0], r & mask);
                }
                "ubfx" => {
                    let lsb = imm(&a[2])?;
                    let width = imm(&a[3])?;
                    let r = (self.g(&a[1]) as u128 >> lsb) & ((1u128 << width.min(127)) - 1);
                    self.p(&a[0], r);
                }
                "ubfiz" => {
                    let lsb = imm(&a[2])?;
                    let width = imm(&a[3])?;
                    let r = ((self.g(&a[1]) as u128 & ((1u128 << width.min(127)) - 1))
                        .wrapping_shl(lsb.min(127) as u32))
                        & mask;
                    self.p(&a[0], r);
                }
                "madd" => {
                    let r = (self.g(&a[3]) as u128)
                        .wrapping_add((self.g(&a[1]) as u128).wrapping_mul(self.g(&a[2]) as u128));
                    self.p(&a[0], r & mask);
                }
                "smaddl" | "umaddl" => {
                    let x1 = self.g(&a[1]) & 0xffff_ffff;
                    let x2 = self.g(&a[2]) & 0xffff_ffff;
                    let r = if op == "smaddl" {
                        let s1 = x1 as u32 as i32 as i64 as i128;
                        let s2 = x2 as u32 as i32 as i64 as i128;
                        (self.g(&a[3]) as i128 + s1.wrapping_mul(s2)) as u128
                    } else {
                        (self.g(&a[3]) as u128).wrapping_add((x1 as u128).wrapping_mul(x2 as u128))
                    };
                    self.p(&a[0], r);
                }
                "sdiv" | "udiv" => {
                    // bug-for-bug: 原 Python 解释器用 `int(nm / dn)`（真除法 -> float -> 截断），
                    // 64 位大整数会丢精度（例 udiv 0xffffffffffffffff/3 得 0x5555555555555400，
                    // 而非精确整数除法的 0x5555555555555555）。这里刻意用 f64 复刻，
                    // 不可改成整数除法，否则与 Python 基准不符。
                    let dn = self.g(&a[2]);
                    let nm = self.g(&a[1]);
                    let q = if op == "sdiv" {
                        let sh = 64 - w;
                        let dn = (s64(dn.wrapping_shl(sh) as u64) >> sh) as f64;
                        let nm = (s64(nm.wrapping_shl(sh) as u64) >> sh) as f64;
                        if dn != 0.0 { (nm / dn) as i128 } else { 0 }
                    } else {
                        if dn != 0 {
                            (nm as f64 / dn as f64) as i128
                        } else {
                            0
                        }
                    };
                    self.p(&a[0], (q as u128) & mask);
                }
                "rev" => {
                    let val = self.g(&a[1]);
                    let nb = (w / 8) as usize;
                    let mut r = 0u128;
                    for i in 0..nb {
                        r |= (((val >> (8 * i)) & 0xff) as u128) << (8 * (nb - 1 - i));
                    }
                    self.p(&a[0], r);
                }
                "rev16" => {
                    let val = self.g(&a[1]) as u128;
                    let mut r = 0u128;
                    let mut sh = 0u32;
                    while sh < w {
                        let hw = (val >> sh) & 0xffff;
                        r |= (((hw & 0xff) << 8) | (hw >> 8)) << sh;
                        sh += 16;
                    }
                    self.p(&a[0], r & mask);
                }
                "ubfm" => {
                    let x = self.g(&a[1]) as u128;
                    let r_ = imm(&a[2])?;
                    let s_ = imm(&a[3])?;
                    let val = if s_ >= r_ {
                        (x >> r_) & ((1u128 << (s_ - r_ + 1).min(127)) - 1)
                    } else {
                        (x & ((1u128 << (s_ + 1).min(127)) - 1))
                            .wrapping_shl((w as u128).wrapping_sub(r_).min(127) as u32)
                    };
                    self.p(&a[0], val & mask);
                }
                "bfi" | "bfxil" | "bfm" => {
                    let x = self.g(&a[1]) as u128;
                    let d = self.g(&a[0]) as u128;
                    let (kind, p1, p2) = if op == "bfm" {
                        let r_ = imm(&a[2])?;
                        let s_ = imm(&a[3])?;
                        if s_ >= r_ {
                            ("bfxil", r_, s_ - r_ + 1)
                        } else {
                            ("bfi", (w as u128 - r_) % w as u128, s_ + 1)
                        }
                    } else {
                        (op.as_str(), imm(&a[2])?, imm(&a[3])?)
                    };
                    let f = (1u128 << p2.min(127)) - 1;
                    let val = if kind == "bfi" {
                        (d & !(f.wrapping_shl(p1.min(127) as u32)))
                            | ((x & f).wrapping_shl(p1.min(127) as u32))
                    } else {
                        (d & !f) | ((x >> p1) & f)
                    };
                    self.p(&a[0], val & mask);
                }
                "extr" => {
                    let hi = self.g(&a[1]) as u128;
                    let lo = self.g(&a[2]) as u128;
                    let n = imm(&a[3])?;
                    let r = ((hi.wrapping_shl(w)) | lo) >> n;
                    self.p(&a[0], r & mask);
                }
                "csel" | "csinc" | "csinv" | "csneg" => {
                    let mut val = self.g(if self.cond(&a[3]) { &a[1] } else { &a[2] }) as u128;
                    if !self.cond(&a[3]) {
                        val = match op.as_str() {
                            "csel" => val,
                            "csinc" => val.wrapping_add(1),
                            "csinv" => !val,
                            "csneg" => val.wrapping_neg(),
                            _ => unreachable!(),
                        };
                    }
                    self.p(&a[0], val & mask);
                }
                "ccmp" | "ccmn" => {
                    if self.cond(&a[3]) {
                        let x = self.g(&a[0]) as u128;
                        let val = self.operand2(&a[..2], 1, w)?;
                        let r = if op == "ccmp" {
                            x.wrapping_sub(val)
                        } else {
                            x.wrapping_add(val)
                        };
                        self.setflags(x, val, r, w, op == "ccmp");
                    } else {
                        let f = imm(&a[2])?;
                        self.n = ((f >> 3) & 1) as u8;
                        self.z = ((f >> 2) & 1) as u8;
                        self.c = ((f >> 1) & 1) as u8;
                        self.v = (f & 1) as u8;
                    }
                }
                "ldr" | "ldrb" | "ldrh" | "ldrsb" | "ldrsh" | "ldrsw" | "ldur" | "ldurb"
                | "ldurh" | "str" | "strb" | "strh" | "stur" | "sturb" | "sturh" => {
                    let nbytes = match op.as_str() {
                        "ldrb" | "ldrsb" | "ldurb" | "sturb" | "strb" => 1u32,
                        "ldrh" | "ldrsh" | "ldurh" | "strh" => 2,
                        "ldrsw" => 4,
                        _ => {
                            if a[0].starts_with('x') {
                                8
                            } else {
                                4
                            }
                        }
                    };
                    let (ad, wb) = self.addr(&a[1], a.get(2).map(String::as_str))?;
                    if op.starts_with("ld") {
                        let mut val = self.rd(ad, nbytes);
                        if matches!(op.as_str(), "ldrsb" | "ldrsh" | "ldrsw") {
                            let sh = 64 - 8 * nbytes;
                            val = (s64(val.wrapping_shl(sh) as u64) >> sh) as u64;
                        }
                        self.p(&a[0], val as u128 & mask);
                    } else {
                        self.wr(ad, self.g(&a[0]), nbytes);
                    }
                    if let Some((reg, val)) = wb {
                        self.p(&reg, val as u128);
                    }
                }
                "stp" | "ldp" | "ldpsw" => {
                    let nbytes = if op == "ldpsw" {
                        4u32
                    } else if a[0].starts_with('x') {
                        8
                    } else {
                        4
                    };
                    let (ad, wb) = self.addr(&a[2], a.get(3).map(String::as_str))?;
                    for i in 0..2 {
                        let at = ad.wrapping_add(i as u64 * nbytes as u64);
                        if op == "stp" {
                            self.wr(at, self.g(&a[i]), nbytes);
                        } else {
                            let mut val = self.rd(at, nbytes);
                            if op == "ldpsw" {
                                val = (s64(val.wrapping_shl(32) as u64) >> 32) as u64;
                            }
                            self.p(&a[i], val as u128);
                        }
                    }
                    if let Some((reg, val)) = wb {
                        self.p(&reg, val as u128);
                    }
                }
                "adr" | "adrp" => self.p(&a[0], imm(&a[1])?),
                "b" => nx = parse_u64(&a[0])?,
                o if o.starts_with("b.") => {
                    if self.cond(&o[2..]) {
                        nx = parse_u64(&a[0])?;
                    }
                }
                "cbz" | "cbnz" => {
                    if (self.g(&a[0]) == 0) == (op == "cbz") {
                        nx = parse_u64(&a[1])?;
                    }
                }
                "tbz" | "tbnz" => {
                    let bit = imm(&a[1])?;
                    let set = ((self.g(&a[0]) as u128 >> bit) & 1) == 0;
                    if set == (op == "tbz") {
                        nx = parse_u64(&a[2])?;
                    }
                }
                "bl" => nx = self.call(parse_u64(&a[0])?, nx)?,
                "blr" => nx = self.call(self.g(&a[0]), nx)?,
                "ret" => {
                    nx = if a.is_empty() {
                        self.x[30]
                    } else {
                        self.g(&a[0])
                    }
                }
                "nop" | "hint" => {}
                _ => {
                    return Err(SimError::Unimplemented {
                        pc,
                        op: op.clone(),
                        ar: ar.clone(),
                    });
                }
            }
            pc = nx;
        }
        Ok(pc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOLDEN: &str = include_str!("../tests/data/a64sim_golden.txt");

    #[derive(Debug)]
    struct Case {
        name: String,
        code: Code,
        init_x: [u64; 31],
        init_sp: u64,
        flags: [u8; 4],
        init_mem: Vec<(u64, u8)>,
        stubs: HashMap<u64, Option<u64>>,
        exp_x: [u64; 31],
        exp_sp: u64,
        exp_flags: [u8; 4],
        exp_mem: Vec<(u64, u8)>,
        exp_seen: Vec<u64>,
        exp_steps: u64,
    }

    fn words(line: &str) -> Vec<&str> {
        line.split_whitespace().collect()
    }

    fn parse_xs(rest: &str, what: &str) -> [u64; 31] {
        let mut out = [0u64; 31];
        for (i, tok) in words(rest).iter().enumerate() {
            assert!(i < 31, "{} 超过 31 个寄存器 ({})", what, rest);
            out[i] = parse_u64(tok).unwrap();
        }
        out
    }

    fn parse_mem(rest: &str) -> Vec<(u64, u8)> {
        words(rest)
            .iter()
            .map(|tok| {
                let (a, b) = tok.split_once(':').unwrap();
                (parse_u64(a).unwrap(), u8::from_str_radix(b, 10).unwrap())
            })
            .collect()
    }

    fn parse_code(rest: &str) -> Code {
        let mut code = Code::new();
        for chunk in rest.split(";;") {
            let p: Vec<&str> = chunk.splitn(3, '|').collect();
            assert_eq!(p.len(), 3, "坏 CODE 段: {}", chunk);
            code.insert(
                parse_u64(p[0]).unwrap(),
                (p[1].to_string(), p[2].to_string()),
            );
        }
        code
    }

    fn parse_golden() -> Vec<Case> {
        let mut cases = Vec::new();
        let lines: Vec<&str> = GOLDEN.lines().collect();
        let mut i = 0;
        while i < lines.len() {
            if !lines[i].starts_with("CASE ") {
                i += 1;
                continue;
            }
            let name = lines[i][5..].to_string();
            let code = parse_code(lines[i + 1].strip_prefix("CODE ").unwrap());
            let start = parse_u64(lines[i + 2].strip_prefix("START ").unwrap()).unwrap();
            assert_eq!(start, 0x1000);
            let init_x = parse_xs(lines[i + 3].strip_prefix("INIT_X ").unwrap(), "INIT_X");
            let init_sp = parse_u64(lines[i + 4].strip_prefix("INIT_SP ").unwrap()).unwrap();
            let fl = words(lines[i + 5].strip_prefix("INIT_FLAGS ").unwrap());
            let flags = [
                fl[0].parse().unwrap(),
                fl[1].parse().unwrap(),
                fl[2].parse().unwrap(),
                fl[3].parse().unwrap(),
            ];
            let init_mem = parse_mem(lines[i + 6].strip_prefix("INIT_MEM ").unwrap());
            let stubs: HashMap<u64, Option<u64>> =
                words(lines[i + 7].strip_prefix("STUB ").unwrap())
                    .iter()
                    .map(|tok| {
                        let (a, b) = tok.split_once(':').unwrap();
                        (parse_u64(a).unwrap(), Some(parse_u64(b).unwrap()))
                    })
                    .collect();
            let exp_x = parse_xs(lines[i + 8].strip_prefix("EXPECT_X ").unwrap(), "EXPECT_X");
            let exp_sp = parse_u64(lines[i + 9].strip_prefix("EXPECT_SP ").unwrap()).unwrap();
            let efl = words(lines[i + 10].strip_prefix("EXPECT_FLAGS ").unwrap());
            let exp_flags = [
                efl[0].parse().unwrap(),
                efl[1].parse().unwrap(),
                efl[2].parse().unwrap(),
                efl[3].parse().unwrap(),
            ];
            let exp_mem = parse_mem(lines[i + 11].strip_prefix("EXPECT_MEM ").unwrap());
            let exp_seen = words(lines[i + 12].strip_prefix("EXPECT_SEEN ").unwrap())
                .iter()
                .map(|t| parse_u64(t).unwrap())
                .collect();
            let exp_steps = lines[i + 13]
                .strip_prefix("EXPECT_STEPS ")
                .unwrap()
                .parse()
                .unwrap();
            assert_eq!(lines[i + 14], "END");
            cases.push(Case {
                name,
                code,
                init_x,
                init_sp,
                flags,
                init_mem,
                stubs,
                exp_x,
                exp_sp,
                exp_flags,
                exp_mem,
                exp_seen,
                exp_steps,
            });
            i += 15;
        }
        cases
    }

    #[test]
    fn golden_matches_python_a64sim() {
        let cases = parse_golden();
        assert_eq!(cases.len(), 40, "基准用例数应为 40");
        for c in &cases {
            let mut cpu = Cpu::new(c.code.clone(), c.stubs.clone());
            cpu.x = c.init_x;
            cpu.sp = c.init_sp;
            cpu.n = c.flags[0];
            cpu.z = c.flags[1];
            cpu.c = c.flags[2];
            cpu.v = c.flags[3];
            for (a, b) in &c.init_mem {
                cpu.mem.insert(*a, *b);
            }
            cpu.run(0x1000)
                .unwrap_or_else(|e| panic!("[{}] run 失败: {}", c.name, e));
            assert_eq!(
                cpu.x, c.exp_x,
                "[{}] X 寄存器不符\ngot={:x?}\nexp={:x?}",
                c.name, cpu.x, c.exp_x
            );
            assert_eq!(
                cpu.sp, c.exp_sp,
                "[{}] SP 不符: got={:x} exp={:x}",
                c.name, cpu.sp, c.exp_sp
            );
            assert_eq!(
                [cpu.n, cpu.z, cpu.c, cpu.v],
                c.exp_flags,
                "[{}] NZCV 不符: got={:?} exp={:?}",
                c.name,
                [cpu.n, cpu.z, cpu.c, cpu.v],
                c.exp_flags
            );
            let got_mem: Vec<(u64, u8)> = {
                let mut v: Vec<_> = cpu.mem.iter().map(|(a, b)| (*a, *b)).collect();
                v.sort();
                v
            };
            let mut exp_mem = c.exp_mem.clone();
            exp_mem.sort();
            assert_eq!(
                got_mem, exp_mem,
                "[{}] 内存不符\ngot={:?}\nexp={:?}",
                c.name, got_mem, exp_mem
            );
            let got_seen: Vec<u64> = cpu.seen.iter().copied().collect();
            assert_eq!(
                got_seen, c.exp_seen,
                "[{}] seen 不符\ngot={:x?}\nexp={:x?}",
                c.name, got_seen, c.exp_seen
            );
            assert_eq!(cpu.steps, c.exp_steps, "[{}] steps 不符", c.name);
        }
    }

    #[test]
    fn unimplemented_instruction_returns_err_not_panic() {
        let mut code = Code::new();
        code.insert(0x1000, ("svc".to_string(), "#0".to_string()));
        let mut cpu = Cpu::new(code, HashMap::new());
        let err = cpu.run(0x1000).unwrap_err();
        assert!(matches!(err, SimError::Unimplemented { .. }), "{}", err);
    }

    #[test]
    fn outside_code_returns_err_not_panic() {
        let mut cpu = Cpu::new(Code::new(), HashMap::new());
        let err = cpu.run(0x1000).unwrap_err();
        assert!(matches!(err, SimError::OutsideCode(0x1000)), "{}", err);
    }
}
