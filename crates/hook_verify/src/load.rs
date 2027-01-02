//! load() 前端：复刻 `patch/a64sim.py` 的 `_find_ndk_bin()` 与 `load()`。
//!
//! 用 llvm-objcopy / llvm-objdump 把一段 AArch64 机码反汇编成 `{地址: (指令, 参数)}`。
//! 纯 std，无新依赖；子进程失败、解析失败、地址覆盖不完整均返回 `Err`，不 panic。

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// 定位 NDK bin 目录，复刻 `a64sim.py` 的 `_find_ndk_bin()`。
pub fn find_ndk_bin() -> String {
    if let Ok(v) = std::env::var("NDK_BIN") {
        if !v.is_empty() {
            return v;
        }
    }
    for env in ["ANDROID_NDK_HOME", "ANDROID_NDK_ROOT"] {
        if let Ok(base) = std::env::var(env) {
            if base.is_empty() {
                continue;
            }
            let prebuilt = Path::new(&base).join("toolchains/llvm/prebuilt");
            if let Ok(entries) = std::fs::read_dir(&prebuilt) {
                let mut found: Vec<String> = entries
                    .flatten()
                    .filter_map(|e| {
                        let bin = prebuilt.join(e.file_name()).join("bin");
                        if bin.is_dir() {
                            Some(bin.to_string_lossy().into_owned())
                        } else {
                            None
                        }
                    })
                    .collect();
                found.sort();
                if let Some(f) = found.first() {
                    return f.clone();
                }
            }
        }
    }
    "F:/sdk/android/ndk/29.0.14206865/toolchains/llvm/prebuilt/windows-x86_64/bin".to_string()
}

/// 复刻 `a64sim.py` 的 `EXE`：Windows 下用 `.exe` 后缀。
pub fn exe_suffix(bin: &str) -> String {
    if Path::new(bin).join("llvm-objdump.exe").exists() {
        ".exe".to_string()
    } else {
        String::new()
    }
}

/// load() 的错误。
#[derive(Debug)]
pub enum LoadError {
    Io(String),
    Subprocess {
        cmd: String,
        code: Option<i32>,
        stderr: String,
    },
    Parse(String),
    Coverage(String),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::Io(s) => write!(f, "IO 错误: {s}"),
            LoadError::Subprocess { cmd, code, stderr } => {
                let c = code
                    .map(|x| x.to_string())
                    .unwrap_or_else(|| "无退出码".into());
                write!(f, "子进程失败 ({cmd}) 退出码={c} stderr: {stderr}")
            }
            LoadError::Parse(s) => write!(f, "解析失败: {s}"),
            LoadError::Coverage(s) => write!(f, "地址覆盖断言失败: {s}"),
        }
    }
}

impl std::error::Error for LoadError {}

/// 复刻 `a64sim.py` 的 `load(raw_bytes, start)`：反汇编一段字节，返回 `{地址: (指令, 参数)}`。
pub fn load(raw: &[u8], start: u64) -> Result<BTreeMap<u64, (String, String)>, LoadError> {
    let tmp = temp_dir_for_load();
    std::fs::create_dir_all(&tmp).map_err(|e| LoadError::Io(format!("创建临时目录失败: {e}")))?;
    let res = load_inner(raw, start, &tmp);
    let _ = std::fs::remove_dir_all(&tmp);
    res
}

fn temp_dir_for_load() -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("dolby-load-{}-{}", std::process::id(), nanos))
}

fn load_inner(
    raw: &[u8],
    start: u64,
    tmp: &Path,
) -> Result<BTreeMap<u64, (String, String)>, LoadError> {
    let bin = find_ndk_bin();
    let exe = exe_suffix(&bin);
    let raw_path = tmp.join("a.bin");
    let elf_path = tmp.join("a.o");
    std::fs::write(&raw_path, raw)
        .map_err(|e| LoadError::Io(format!("写 {} 失败: {e}", raw_path.display())))?;

    let objcopy = format!("{}/llvm-objcopy{}", bin, exe);
    let cp = Command::new(&objcopy)
        .args([
            "-I",
            "binary",
            "-O",
            "elf64-littleaarch64",
            "--rename-section=.data=.text,code",
        ])
        .arg(&raw_path)
        .arg(&elf_path)
        .output()
        .map_err(|e| LoadError::Subprocess {
            cmd: objcopy.clone(),
            code: None,
            stderr: format!("启动失败: {e}"),
        })?;
    if !cp.status.success() {
        let stderr = String::from_utf8_lossy(&cp.stderr).into_owned();
        return Err(LoadError::Subprocess {
            cmd: objcopy,
            code: cp.status.code(),
            stderr,
        });
    }

    let objdump = format!("{}/llvm-objdump{}", bin, exe);
    let dp = Command::new(&objdump)
        .args(["-d", "--no-show-raw-insn", "-M", "no-aliases"])
        .arg(&elf_path)
        .output()
        .map_err(|e| LoadError::Subprocess {
            cmd: objdump.clone(),
            code: None,
            stderr: format!("启动失败: {e}"),
        })?;
    if !dp.status.success() {
        let stderr = String::from_utf8_lossy(&dp.stderr).into_owned();
        return Err(LoadError::Subprocess {
            cmd: objdump,
            code: dp.status.code(),
            stderr,
        });
    }
    let txt = String::from_utf8_lossy(&dp.stdout).into_owned();

    let mut code: BTreeMap<u64, (String, String)> = BTreeMap::new();
    for line in txt.split('\n') {
        if let Some((off, op, ar)) = parse_line(line) {
            let (op_out, ar_out) = if is_branch(&op) {
                recompute_branch(&op, ar, off, start)?
            } else {
                (op, ar)
            };
            let ar_out = apply_s0_quirk(&ar_out, raw, off)?;
            code.insert(start + off, (op_out, ar_out));
        }
    }

    let expected: Vec<u64> = (start..start + raw.len() as u64).step_by(4).collect();
    let actual: Vec<u64> = code.keys().copied().collect();
    if actual != expected {
        return Err(LoadError::Coverage(format!(
            "期望 {} 条地址，实际 {} 条；首个差异 期望 {:?} 实际 {:?}",
            expected.len(),
            actual.len(),
            expected.first(),
            actual.first()
        )));
    }
    Ok(code)
}

fn parse_line(line: &str) -> Option<(u64, String, String)> {
    let trimmed = line.trim_start();
    let colon = trimmed.find(':')?;
    let addr_str = trimmed[..colon].trim();
    if addr_str.is_empty() {
        return None;
    }
    let off = u64::from_str_radix(addr_str, 16).ok()?;
    let after = &trimmed[colon + 1..];
    let after = after.trim_start();
    if after.is_empty() {
        return None;
    }
    let op_end = after.find(|c: char| c.is_whitespace())?;
    let op = after[..op_end].to_string();
    let rest = after[op_end..].trim_start();
    let ar = match rest.find("//") {
        Some(i) => rest[..i].trim().to_string(),
        None => rest.trim().to_string(),
    };
    let ar = strip_labels(&ar);
    Some((off, op, ar))
}

fn strip_labels(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '<' {
            while let Some(&c2) = chars.peek() {
                if c2 == '>' {
                    chars.next();
                    break;
                }
                chars.next();
            }
            while out.ends_with(' ') || out.ends_with('\t') {
                out.pop();
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn is_branch(op: &str) -> bool {
    matches!(
        op,
        "b" | "bl" | "cbz" | "cbnz" | "tbz" | "tbnz" | "adr" | "adrp"
    ) || op.starts_with("b.")
}

fn recompute_branch(
    op: &str,
    ar: String,
    off: u64,
    start: u64,
) -> Result<(String, String), LoadError> {
    let parts: Vec<&str> = ar.split(", ").collect();
    let t = parts
        .last()
        .ok_or_else(|| LoadError::Parse(format!("分支参数为空: {op}")))?;
    // 不同 LLVM 版本的 objdump 对 ADR/ADRP 有两种写法，都要能解析：
    //   绝对式   `adr x8, 0x2e3fd0`（较新 LLVM，值是节内绝对地址）
    //   立即数式 `adr x8, #0xe0c`（较老 LLVM，值是相对指令地址的字节偏移）
    // 只认绝对式的话，换个 objdump 版本整段反汇编就失败。
    let (t_str, immediate) = match t.strip_prefix('#') {
        Some(rest) => (rest, true),
        None => (*t, false),
    };
    let t_str = t_str.trim_start_matches("0x");
    let t_val = u64::from_str_radix(t_str, 16)
        .map_err(|e| LoadError::Parse(format!("分支目标解析失败 {t}: {e}")))?;
    let pc = start.wrapping_add(off);
    let tgt = if immediate {
        if op == "adrp" {
            (pc & !0xfff).wrapping_add(t_val)
        } else {
            pc.wrapping_add(t_val)
        }
    } else if op == "adrp" {
        t_val
            .wrapping_sub(off & !0xfff)
            .wrapping_add((start.wrapping_add(off)) & !0xfff)
    } else {
        t_val.wrapping_add(start)
    };
    let h: Vec<&str> = parts[..parts.len() - 1].to_vec();
    let mut new_parts: Vec<String> = h.iter().map(|s| s.to_string()).collect();
    new_parts.push(format!("0x{:x}", tgt));
    Ok((op.to_string(), new_parts.join(", ")))
}

fn apply_s0_quirk(ar: &str, raw: &[u8], off: u64) -> Result<String, LoadError> {
    let o = off as usize;
    let end = (o + 4).min(raw.len());
    let slice = raw.get(o..end).unwrap_or(&[]);
    let mut buf = [0u8; 4];
    for (i, b) in slice.iter().enumerate() {
        buf[i] = *b;
    }
    let w = u32::from_le_bytes(buf);
    if (w & 0x3b200c00) == 0x38200800 && (w >> 12) & 1 == 0 {
        Ok(sub_shift_zero(ar))
    } else {
        Ok(ar.to_string())
    }
}

fn sub_shift_zero(ar: &str) -> String {
    let mut out = ar.to_string();
    for kw in ["lsl", "uxtw", "sxtw"] {
        let mut search_from = 0;
        while let Some(pos) = out[search_from..].find(&format!("{kw} #")) {
            let abs = search_from + pos;
            let after = &out[abs + kw.len() + 2..];
            let num_len = after.chars().take_while(|c| c.is_ascii_digit()).count();
            if num_len > 0 {
                let end = abs + kw.len() + 2 + num_len;
                out.replace_range(abs..end, &format!("{kw} #0"));
                search_from = abs + kw.len() + 2;
            } else {
                search_from = abs + kw.len() + 2;
            }
        }
    }
    out
}
