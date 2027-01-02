//! B 段功能执行路径：复刻 `patch/run_hook_ac4.py` 的 B 段（行 93–905）。
//!
//! 只依赖成品机码 `HOOK[:STR]` 反汇编后的 `Code`，不依赖 LIB/ORIG 全字节（那是 A 段）。
//! 复用 `a64sim::Cpu`（含闭包 stub）与 `load::load`。每条 check 产出 `(name, passed, detail)`，
//! 最终以 TSV `{name}\t{passed}\t{detail}` 输出，供 `runner_parity` 逐行比对。
//!
//! 缺 asset（load 失败）时整体走 Skipped，不 panic。

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::a64sim::{Code, Cpu, RET};
use crate::slice::ByteSource;

thread_local! {
    /// 复刻 `run_hook_ac4.py` 行 27 的全局 LOGARGS（log stub 记录的全部数字参数）。
    static LOGARGS: RefCell<Vec<Vec<u64>>> = const { RefCell::new(Vec::new()) };
}

/// 常量地址（复刻 run_hook_ac4.py 行 13–14）。
pub const AT: u64 = 0x2e25c0;
pub const QMEM: u64 = 0x2dc6c0;
pub const LOG: u64 = 0x2dc550;
pub const PROP: u64 = 0x2e2580;
pub const DEC: u64 = 0x2dc730;
pub const OAMD: u64 = 0x234164;
pub const PROCOUT: u64 = 0x2cf680;
pub const MEMCPY: u64 = 0x2dcf00;
pub const MEMSET: u64 = 0x2dcf10;
pub const CTX_SZ: u64 = 170144;
pub const CTX_OUT: u64 = 116624;
pub const TABLE: u64 = 0x157318;
pub const EXT: u64 = 0x6000;

// ---------------------------------------------------------------------------
// 输出结构
// ---------------------------------------------------------------------------

/// 单条 check 结果。
#[derive(Debug)]
pub struct CheckResult {
    pub name: String,
    pub passed: bool,
    pub detail: String,
}

/// B 段整体运行结果。
#[derive(Debug)]
pub enum RunOutcome {
    Passed(Vec<CheckResult>),
    Skipped(&'static str),
    Failed(Vec<CheckResult>),
}

// ---------------------------------------------------------------------------
// Python repr 格式化辅助（detail 文案需与 Python tuple/list repr 逐字一致）
// ---------------------------------------------------------------------------

fn py_hex(v: u64) -> String {
    format!("0x{:x}", v)
}

/// Python tuple 中的 `hex(v)` 元素（repr 后带单引号）。
fn py_hex_str(v: u64) -> String {
    format!("'{}'", py_hex(v))
}

fn py_int(v: i64) -> String {
    format!("{}", v)
}

fn py_str(s: &str) -> String {
    format!("'{}'", s)
}

/// 格式化一个调用记录列表（Python list of tuples repr）。
fn py_calls(calls: &[Vec<String>]) -> String {
    let inner: Vec<String> = calls
        .iter()
        .map(|c| {
            let t: Vec<String> = c
                .iter()
                .map(|x| {
                    if x.chars().all(|ch| ch.is_ascii_digit() || ch == '-') {
                        py_int(x.parse::<i64>().unwrap_or(0))
                    } else {
                        py_str(x)
                    }
                })
                .collect();
            format!("({})", t.join(", "))
        })
        .collect();
    format!("[{}]", inner.join(", "))
}

/// 格式化字符串列表（Python list of str repr）。
fn py_str_list(v: &[String]) -> String {
    let inner: Vec<String> = v.iter().map(|x| py_str(x)).collect();
    format!("[{}]", inner.join(", "))
}

/// 格式化整数列表（Python list repr）。
fn py_int_list(v: &[i64]) -> String {
    let inner: Vec<String> = v.iter().map(|x| py_int(*x)).collect();
    format!("[{}]", inner.join(", "))
}

/// 格式化混合列表（Python list repr，元素可能是 int 或 str）。
fn py_mixed_list(v: &[String]) -> String {
    let inner: Vec<String> = v
        .iter()
        .map(|x| {
            if x.chars()
                .all(|ch| ch.is_ascii_digit() || ch == '-' || ch == '+')
                && x.parse::<i64>().is_ok()
            {
                py_int(x.parse::<i64>().unwrap())
            } else {
                py_str(x)
            }
        })
        .collect();
    format!("[{}]", inner.join(", "))
}

fn py_bool(v: bool) -> String {
    if v { "True" } else { "False" }.to_string()
}

// ---------------------------------------------------------------------------
// Cpu 内存读写辅助（复刻 Python rd/wr/put/cstr）
// ---------------------------------------------------------------------------

fn rd(c: &Cpu, addr: u64, n: usize) -> u64 {
    let mut v = 0u64;
    for i in 0..n {
        let b = c.mem.get(&(addr + i as u64)).copied().unwrap_or(0);
        v |= (b as u64) << (8 * i);
    }
    v
}

fn wr(c: &mut Cpu, addr: u64, val: u64, n: usize) {
    for i in 0..n {
        c.mem
            .insert(addr + i as u64, ((val >> (8 * i)) & 0xff) as u8);
    }
}

fn put(c: &mut Cpu, addr: u64, data: &[u8]) {
    for (i, b) in data.iter().enumerate() {
        c.mem.insert(addr + i as u64, *b);
    }
}

/// 读 C 字符串（到 \0 为止）。
fn cstr(c: &Cpu, addr: u64) -> String {
    let mut out = Vec::new();
    let mut a = addr;
    while let Some(&b) = c.mem.get(&a) {
        if b == 0 {
            break;
        }
        out.push(b);
        a += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// s16 有符号解释（复刻 run_hook_ac4.py 行 650）。
fn s16(v: u64) -> i64 {
    if v >= 0x8000 {
        (v as i64) - 65536
    } else {
        v as i64
    }
}

// ---------------------------------------------------------------------------
// parse / GOOD / BAD / SPAT（复刻行 139–176）
// ---------------------------------------------------------------------------

struct Parsed {
    ch: i64,
    force: bool,
    endp: u64,
    mx: u64,
}

fn parse(v: Option<&str>) -> Option<Parsed> {
    let s = v?;
    if s.is_empty() {
        return None;
    }
    let (ch, mut s) = if let Some(rest) = s.strip_prefix("12") {
        (12i64, rest)
    } else if let Some(rest) = s.strip_prefix('6') {
        (6i64, rest)
    } else if let Some(rest) = s.strip_prefix('8') {
        (8i64, rest)
    } else {
        return None;
    };
    let mut force = false;
    if let Some(rest) = s.strip_prefix('f') {
        force = true;
        s = rest;
    }
    let mut endp = if ch == 12 {
        0x2f00u64
    } else {
        (ch as u64) << 8
    };
    let mut mx = if ch == 12 {
        0x2fffu64
    } else {
        ((ch as u64) << 8) | 0xff
    };
    if !s.is_empty() {
        if !s.starts_with(',') {
            return None;
        }
        let parts: Vec<&str> = s[1..].split(',').collect();
        if parts.len() > 2
            || parts
                .iter()
                .any(|p| p.is_empty() || p.len() > 4 || p.bytes().any(|b| !b.is_ascii_hexdigit()))
        {
            return None;
        }
        endp = u64::from_str_radix(parts[0], 16).ok()?;
        if endp == 0 {
            return None;
        }
        if parts.len() == 2 {
            mx = u64::from_str_radix(parts[1], 16).ok()?;
            if !matches!(mx, 0x2ff | 0x3ff | 0x6ff | 0x8ff | 0x2fff) {
                return None;
            }
        }
    }
    Some(Parsed {
        ch,
        force,
        endp,
        mx,
    })
}

const GOOD: &[&str] = &[
    "8",
    "6",
    "12",
    "8f",
    "6f",
    "12f",
    "12,2f00",
    "12f,2f00,2fff",
    "8,800",
    "8,800,8ff",
    "6f,600,6ff",
    "8,ABC",
    "8,810,3ff",
    "8,1,2ff",
    "6,fFfF",
    "8f,211",
    "8,800,2Ff",
    "8,800,3fF",
    "8,800,6FF",
    "8,800,08ff",
    "8,800,02FF",
    "8,0800,8ff",
    "8,a,8ff",
    "8,aB,3FF",
    "8,abcd",
    "8,ABCD",
    "8,a0b,6Ff",
    "6f,fFfF,8fF",
    "8,Ab,2ff",
    "8,1a,3ff",
    "8,1A,6ff",
    "8,1aB,8ff",
];
const BAD: &[&str] = &[
    "",
    "1",
    "13",
    "7",
    "2",
    "88",
    "8x",
    "8,",
    "8,0",
    "8,12345",
    "8,800,",
    "8,800,700",
    "8,800,8ff,",
    "8ff",
    "8,g",
    "f8",
    " 8",
    "8f,",
    "8ff,800",
    "8,800,8ff0",
    "6,,6ff",
    "9",
    "8F",
    "8,800 ",
    "8,800,0",
    "8,800,ffff",
    "8,800,8fg",
    "8,800,8Fg",
    "8,800,2f",
    "8,800,3f ",
    "8,abcde",
    "8,ABCDE",
    "8,aBcG",
    "8,800,,",
    "8,800,0x8ff",
    "8,0x800",
];
const SPAT: &[Option<&str>] = &[
    None,
    Some(""),
    Some("0"),
    Some("1"),
    Some("2"),
    Some("3"),
    Some("12"),
    Some("21"),
    Some("/"),
];

// ---------------------------------------------------------------------------
// make / run（复刻行 94–136）
// ---------------------------------------------------------------------------

/// 构造一个带闭包 stub 的 Cpu，写入 HOOK。
fn make(
    code: &Code,
    hook: &[u8],
    props: &HashMap<String, String>,
    calls: &Rc<RefCell<Vec<Vec<String>>>>,
    extra_stubs: HashMap<u64, Box<dyn FnMut(&mut Cpu) -> Option<u64>>>,
) -> Cpu {
    make_with_props(
        code,
        hook,
        &Rc::new(RefCell::new(props.clone())),
        calls,
        extra_stubs,
    )
}

/// 与 `make` 相同，但 props 为共享可变单元（供分组 5 每帧更新属性）。
fn make_with_props(
    code: &Code,
    hook: &[u8],
    props: &Rc<RefCell<HashMap<String, String>>>,
    calls: &Rc<RefCell<Vec<Vec<String>>>>,
    extra_stubs: HashMap<u64, Box<dyn FnMut(&mut Cpu) -> Option<u64>>>,
) -> Cpu {
    let mut stubs: HashMap<u64, Option<u64>> = HashMap::new();
    let mut closures = extra_stubs;

    {
        // prop stub
        let props_ref = Rc::clone(props);
        let calls_ref = Rc::clone(calls);
        let prop = move |c: &mut Cpu| -> Option<u64> {
            let name = cstr(c, c.x[0]);
            let v = props_ref.borrow().get(&name).cloned().unwrap_or_default();
            let bytes: Vec<u8> = v.as_bytes().to_vec();
            let mut buf = bytes.clone();
            buf.push(0);
            put(c, c.x[1], &buf);
            let ret = if v.is_empty() {
                0u64
            } else {
                bytes.len() as u64
            };
            calls_ref.borrow_mut().push(vec!["prop".to_string(), name]);
            Some(ret)
        };
        closures.insert(PROP, Box::new(prop));
    }
    {
        // log stub
        let calls_ref = Rc::clone(calls);
        let log = move |c: &mut Cpu| -> Option<u64> {
            let mut args: Vec<u64> = (3..8).map(|i| c.x[i] & 0xffffffff).collect();
            for i in 0..5 {
                args.push(rd(c, c.sp + 8 * i, 4));
            }
            LOGARGS.with(|l| l.borrow_mut().push(args));
            calls_ref.borrow_mut().push(vec![
                "log".to_string(),
                py_int((c.x[0] & 0xffffffff) as i64),
                cstr(c, c.x[1]),
                cstr(c, c.x[2]),
                py_int((c.x[3] & 0xffffffff) as i64),
                py_int((c.x[4] & 0xffffffff) as i64),
                py_int((c.x[5] & 0xffffffff) as i64),
            ]);
            Some(0)
        };
        closures.insert(LOG, Box::new(log));
    }
    {
        // qmem stub
        let props_ref = Rc::clone(props);
        let calls_ref = Rc::clone(calls);
        let qmem = move |c: &mut Cpu| -> Option<u64> {
            calls_ref.borrow_mut().push(vec![
                "qmem".to_string(),
                py_int(c.x[0] as i64),
                py_int(c.x[1] as i64),
                py_int(rd(c, c.x[0], 4) as i64),
                py_int(rd(c, c.x[0] + 4, 4) as i64),
                py_int(rd(c, c.x[0] + 8, 4) as i64),
            ]);
            wr(c, c.x[1], 0x1008, 8);
            wr(c, c.x[1] + 8, 0x2000, 8);
            Some(
                props_ref
                    .borrow()
                    .get("_qret")
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(0),
            )
        };
        closures.insert(QMEM, Box::new(qmem));
    }
    {
        // memcpy stub
        let memcpy = move |c: &mut Cpu| -> Option<u64> {
            let dst = c.x[0];
            let src = c.x[1];
            let n = c.x[2];
            for i in 0..n {
                c.mem
                    .insert(dst + i, c.mem.get(&(src + i)).copied().unwrap_or(0));
            }
            Some(dst)
        };
        closures.insert(MEMCPY, Box::new(memcpy));
    }
    {
        // memset stub
        let memset = move |c: &mut Cpu| -> Option<u64> {
            let dst = c.x[0];
            let val = (c.x[1] & 0xff) as u8;
            let n = c.x[2];
            for i in 0..n {
                c.mem.insert(dst + i, val);
            }
            Some(dst)
        };
        closures.insert(MEMSET, Box::new(memset));
    }

    let mut cpu = Cpu::new(code.clone(), stubs);
    for (addr, f) in closures {
        cpu.set_closure(addr, f);
    }
    put(&mut cpu, AT, hook);
    cpu
}

/// 运行入口，保留 x19-x29，返回是否栈与保留寄存器不变。
fn run(c: &mut Cpu, entry: u64, covered: &mut std::collections::BTreeSet<u64>) -> bool {
    let mut keep: HashMap<usize, u64> = HashMap::new();
    for i in 19..30 {
        keep.insert(i, c.x[i]);
    }
    let sp = c.sp;
    c.run(AT + entry).unwrap();
    covered.extend(c.seen.iter().copied());
    c.sp == sp && keep.iter().all(|(&i, &v)| c.x[i] == v)
}

// ---------------------------------------------------------------------------
// 分组 1：声道
// ---------------------------------------------------------------------------

fn group1_channels(
    code: &Code,
    hook: &[u8],
    checks: &mut Vec<CheckResult>,
    covered: &mut std::collections::BTreeSet<u64>,
) {
    let calls: Rc<RefCell<Vec<Vec<String>>>> = Rc::new(RefCell::new(Vec::new()));
    let mut all: Vec<Option<&str>> = GOOD.iter().map(|s| Some(*s)).collect();
    all.extend(BAD.iter().map(|s| Some(*s)));
    all.push(None);
    for v in &all {
        for st in SPAT {
            let mut props: HashMap<String, String> = HashMap::new();
            if let Some(s) = *v {
                props.insert("debug.mio.dolby.ac4mc".to_string(), s.to_string());
            }
            if let Some(s) = *st {
                props.insert("debug.mio.dolby.spat".to_string(), s.to_string());
            }
            calls.borrow_mut().clear();
            let mut c = make(code, hook, &props, &calls, HashMap::new());
            c.x[0] = 0x6000;
            let ok = run(&mut c, 12, covered);
            let m = parse(*v);
            let want = if m.is_none()
                || (!m.as_ref().unwrap().force && !matches!(*st, Some("1") | Some("2")))
            {
                2
            } else {
                m.as_ref().unwrap().ch
            };
            let got = (c.x[0] & 0xffffffff) as i64;
            let name = format!(
                "声道：属性[{}] 标记[{}] -> {}",
                v.map(|s| s.to_string())
                    .unwrap_or_else(|| "None".to_string()),
                st.map(|s| s.to_string())
                    .unwrap_or_else(|| "None".to_string()),
                want
            );
            let detail = format!("({}, {})", py_int(got), py_calls(&calls.borrow()));
            checks.push(CheckResult {
                name,
                passed: ok && got == want,
                detail,
            });
        }
    }
}

// ---------------------------------------------------------------------------
// 分组 2/3：算内存 / 打开
// ---------------------------------------------------------------------------

fn group23_mem_open(
    code: &Code,
    hook: &[u8],
    checks: &mut Vec<CheckResult>,
    covered: &mut std::collections::BTreeSet<u64>,
) {
    let S: u64 = 0x7fff0000;
    let P: u64 = 0x5000;
    let O: u64 = 0x5100;
    let BASE: u64 = 0x8000;
    let exts = [(EXT, ""), (0, "=空"), (EXT + 4, "没对齐")];
    let nvals: Vec<i64> = vec![2, -1, 0, 6, 8, 7, 12, 0x108, 0x10006];
    let vvals: Vec<Option<&str>> = vec![
        None,
        Some("8"),
        Some("6"),
        Some("12"),
        Some("12f,2f00,2fff"),
        Some("8,800,6ff"),
        Some("6,600,6ff"),
        Some("8f,810,3ff"),
        Some("6f"),
        Some("bad"),
    ];
    let groups = [("算内存", 0u64, 0x60u64), ("打开", 4u64, 0x70u64)];
    for (which, entry, slot) in groups {
        for n in &nvals {
            for v in &vvals {
                for (ext, ext_suffix) in &exts {
                    let calls: Rc<RefCell<Vec<Vec<String>>>> = Rc::new(RefCell::new(Vec::new()));
                    let mut props: HashMap<String, String> = HashMap::new();
                    if let Some(s) = v {
                        props.insert("debug.mio.dolby.ac4mc".to_string(), s.to_string());
                    }
                    props.insert("debug.mio.dolby.spat".to_string(), "1".to_string());
                    props.insert("_qret".to_string(), "0".to_string());
                    let mut c = make(code, hook, &props, &calls, HashMap::new());
                    c.sp = S;
                    wr(&mut c, S + slot, *ext, 8);
                    wr(
                        &mut c,
                        S + if slot == 0x60 { 0x70 } else { 0x60 },
                        0xbadbad,
                        8,
                    );
                    wr(&mut c, EXT + 0x3c, *n as u64, 4);
                    wr(&mut c, EXT + 4 + 0x3c, 8, 4);
                    wr(&mut c, P, 1, 4);
                    wr(&mut c, P + 4, 0x3ff, 4);
                    wr(&mut c, P + 8, 0x1234, 4);
                    wr(&mut c, BASE + 0x110, 2, 4);
                    wr(&mut c, BASE + 0x80, 0x200, 4);
                    wr(&mut c, BASE + 0x7c, 0, 4);
                    wr(&mut c, BASE + 0x84, 0x77, 4);
                    c.x[0] = P;
                    c.x[1] = O;
                    c.x[21] = BASE;
                    let ok = run(&mut c, entry, covered);
                    let on = *ext == EXT && (*n == 6 || *n == 8 || *n == 12);
                    let m = parse(*v);
                    let def_ep = if *n == 12 { 0x2f00 } else { (*n as u64) << 8 };
                    let def_mx = if *n == 12 {
                        0x2fff
                    } else {
                        ((*n as u64) << 8) | 0xff
                    };
                    let (endp, mx) = match &m {
                        Some(m) if on && m.ch == *n => (m.endp, m.mx),
                        _ => (def_ep, def_mx),
                    };
                    let cb = calls.borrow();
                    let q: Vec<&Vec<String>> =
                        cb.iter().filter(|x| x[0].as_str() == "qmem").collect();
                    let logs: Vec<&Vec<String>> =
                        cb.iter().filter(|x| x[0].as_str() == "log").collect();
                    let mut good = ok
                        && c.x[0] == 0
                        && q.len() == 1
                        && q[0][1] == py_int(P as i64)
                        && q[0][2] == py_int(O as i64)
                        && q[0][3] == "1"
                        && q[0][4] == py_int(if on { mx as i64 } else { 0x3ff })
                        && q[0][5] == py_int(if on && *n == 12 { 0 } else { 0x1234 });
                    if on && *n == 12 {
                        let want_out1 = (((0x1008 + 0x2000 + 15) & !15) - 0x1008) + CTX_SZ;
                        good = good && rd(&c, O + 8, 8) == want_out1;
                        if which == "算内存" {
                            good = good && rd(&c, P + 4, 4) == 0x8ff;
                        } else {
                            good = good && rd(&c, P + 4, 4) == mx;
                        }
                    }
                    if which == "打开" {
                        good = good
                            && rd(&c, BASE + 0x110, 4) == if on { *n as u64 } else { 2 }
                            && rd(&c, BASE + 0x80, 4) == if on { endp } else { 0x200 }
                            && rd(&c, BASE + 0x7c, 4) == 0
                            && rd(&c, BASE + 0x84, 4) == 0x77;
                        let expected_logs = if on {
                            vec![vec![
                                "log".to_string(),
                                "4".to_string(),
                                "DolbyFix".to_string(),
                                "AC4 multichannel: %d ch, output 0x%x, max 0x%x".to_string(),
                                py_int(*n),
                                py_int(endp as i64),
                                py_int(mx as i64),
                            ]]
                        } else {
                            Vec::new()
                        };
                        let got_logs: Vec<Vec<String>> =
                            logs.iter().map(|x| (*x).clone()).collect();
                        good = good && got_logs == expected_logs;
                    } else {
                        good = good && logs.is_empty() && rd(&c, BASE + 0x110, 4) == 2;
                    }
                    let name = format!(
                        "{}：启动时 {} 声道 属性[{}] ext{}",
                        which,
                        n,
                        v.map(|s| s.to_string())
                            .unwrap_or_else(|| "None".to_string()),
                        ext_suffix
                    );
                    let detail = format!(
                        "({}, {}, {})",
                        py_calls(&cb),
                        py_hex_str(rd(&c, P + 4, 4)),
                        py_int(rd(&c, O + 8, 8) as i64)
                    );
                    checks.push(CheckResult {
                        name,
                        passed: good,
                        detail,
                    });
                }
            }
        }
    }
    // 2b/3b: 12 声道 query_mem 失败不扩展 out[1]
    for (which, entry, slot) in [("算内存失败", 0u64, 0x60u64), ("打开失败", 4u64, 0x70u64)]
    {
        let calls: Rc<RefCell<Vec<Vec<String>>>> = Rc::new(RefCell::new(Vec::new()));
        let mut props: HashMap<String, String> = HashMap::new();
        props.insert("_qret".to_string(), "7".to_string());
        props.insert("debug.mio.dolby.ac4mc".to_string(), "12f".to_string());
        let mut c = make(code, hook, &props, &calls, HashMap::new());
        c.sp = S;
        wr(&mut c, S + slot, EXT, 8);
        wr(&mut c, EXT + 0x3c, 12u64, 4);
        wr(&mut c, P, 1, 4);
        wr(&mut c, P + 4, 0x3ff, 4);
        wr(&mut c, P + 8, 1, 4);
        c.x[0] = P;
        c.x[1] = O;
        c.x[21] = BASE;
        let ok = run(&mut c, entry, covered);
        let name = format!("{}：12 声道返回错码且不改 out[1]", which);
        let detail = format!(
            "({}, {})",
            py_int((c.x[0] & 0xffffffff) as i64),
            py_int(rd(&c, O + 8, 8) as i64)
        );
        checks.push(CheckResult {
            name,
            passed: ok && c.x[0] == 7 && rd(&c, O + 8, 8) == 0x2000,
            detail,
        });
    }
}

// ---------------------------------------------------------------------------
// 分组 4：输出方式
// ---------------------------------------------------------------------------

fn group4_output_mode(
    code: &Code,
    hook: &[u8],
    checks: &mut Vec<CheckResult>,
    covered: &mut std::collections::BTreeSet<u64>,
) {
    let TB: u64 = 0x9000;
    let BASE: u64 = 0x8000;
    let chs: Vec<i64> = vec![2, 1, 0, -1, 6, 8, 12];
    let idxs: Vec<i64> = vec![0, 1, 2];
    let vvals: Vec<Option<&str>> = vec![
        None,
        Some("8"),
        Some("12"),
        Some("8,810"),
        Some("6,600"),
        Some("12,2f00"),
        Some("8f,800,3ff"),
        Some("bad"),
    ];
    let tbl = [0x200u64, 0x211, 0x210];
    for ch in &chs {
        for idx in &idxs {
            for v in &vvals {
                let calls: Rc<RefCell<Vec<Vec<String>>>> = Rc::new(RefCell::new(Vec::new()));
                let mut props: HashMap<String, String> = HashMap::new();
                if let Some(s) = v {
                    props.insert("debug.mio.dolby.ac4mc".to_string(), s.to_string());
                }
                let mut c = make(code, hook, &props, &calls, HashMap::new());
                for (i, t) in tbl.iter().enumerate() {
                    wr(&mut c, TB + 4 * i as u64, *t, 4);
                }
                c.x[9] = TB;
                c.x[8] = *idx as u64;
                c.x[20] = BASE;
                c.x[1] = 0x1234;
                wr(&mut c, BASE + 0x110, *ch as u64, 4);
                let ok = run(&mut c, 8, covered);
                let m = parse(*v);
                let mc = *ch == 6 || *ch == 8 || *ch == 12;
                let def_ep = if *ch == 12 { 0x2f00 } else { (*ch as u64) << 8 };
                let want = if mc {
                    match &m {
                        Some(m) if m.ch == *ch => m.endp,
                        _ => def_ep,
                    }
                } else {
                    tbl[*idx as usize]
                };
                let cb = calls.borrow();
                let logs: Vec<&Vec<String>> =
                    cb.iter().filter(|x| x[0].as_str() == "log").collect();
                let mut good = ok
                    && (c.x[3] & 0xffffffff) == want
                    && c.x[1] == 0x1234
                    && c.x[20] == BASE
                    && c.x[30] == RET;
                let expected_logs = if mc {
                    vec![vec![
                        "log".to_string(),
                        "4".to_string(),
                        "DolbyFix".to_string(),
                        "AC4 multichannel: output 0x%x for %d ch".to_string(),
                        py_int(want as i64),
                        py_int(*ch),
                        logs.first()
                            .map(|x| x[6].clone())
                            .unwrap_or_else(|| "0".to_string()),
                    ]]
                } else {
                    Vec::new()
                };
                let got_logs: Vec<Vec<String>> = logs.iter().map(|x| (*x).clone()).collect();
                good = good && got_logs == expected_logs;
                if !mc {
                    good = good && cb.is_empty();
                }
                let name = format!(
                    "输出方式：{} 声道 模式 {} 属性[{}] -> 0x{:x}",
                    if *ch < 100 { *ch } else { -1 },
                    idx,
                    v.map(|s| s.to_string())
                        .unwrap_or_else(|| "None".to_string()),
                    want
                );
                let detail = format!("({}, {})", py_hex_str(c.x[3]), py_calls(&cb));
                checks.push(CheckResult {
                    name,
                    passed: good,
                    detail,
                });
            }
        }
    }
}

// 分组 5：播放中切换
// ---------------------------------------------------------------------------

const SETTLE: i64 = 12;
const ORIGPC: u64 = 0x2d1790;
const OP: u64 = 0x2cf384;
const CLOSE: u64 = 0x2cf568;
const SELF: u64 = 0xa000;
const CLI: u64 = 0xb000;
const EXEC: u64 = 0xc000;
const WRAP: u64 = 0x8000;
const NEW1: u64 = 0xd000;
const NEW2: u64 = 0xe000;
const SW: &str = "AC4 multichannel: switch %d -> %d ch, now %d";

fn want_of(v: Option<&str>, st: Option<&str>) -> i64 {
    match parse(v) {
        None => 2,
        Some(m) if !m.force && !matches!(st, Some("1") | Some("2")) => 2,
        Some(m) => m.ch,
    }
}

/// frames_env：构造播放中切换的环境（复刻行 274–306）。
/// 复刻 `run_hook_ac4.py` 行 274–306。
struct FramesEnv {
    cpu: Cpu,
    props: Rc<RefCell<HashMap<String, String>>>,
    calls: Rc<RefCell<Vec<Vec<String>>>>,
}

fn frames_env(
    code: &Code,
    hook: &[u8],
    cur: u64,
    opens: &[u64],
    fields: &[(u64, u64)],
) -> FramesEnv {
    let calls: Rc<RefCell<Vec<Vec<String>>>> = Rc::new(RefCell::new(Vec::new()));
    let props: Rc<RefCell<HashMap<String, String>>> = Rc::new(RefCell::new(HashMap::new()));
    let it: Rc<RefCell<std::vec::IntoIter<u64>>> =
        Rc::new(RefCell::new(opens.to_vec().into_iter()));
    let mut extra: HashMap<u64, Box<dyn FnMut(&mut Cpu) -> Option<u64>>> = HashMap::new();
    {
        let calls_ref = Rc::clone(&calls);
        extra.insert(
            ORIGPC,
            Box::new(move |c: &mut Cpu| {
                calls_ref
                    .borrow_mut()
                    .push(vec!["orig".to_string(), py_int(c.x[0] as i64)]);
                None
            }),
        );
    }
    {
        let calls_ref = Rc::clone(&calls);
        let it_ref = Rc::clone(&it);
        extra.insert(
            OP,
            Box::new(move |c: &mut Cpu| {
                let ncur = c.rd(EXT + 0x3c, 4);
                calls_ref.borrow_mut().push(vec![
                    "open".to_string(),
                    py_int(c.x[0] as i64),
                    py_int(c.x[1] as i64),
                    py_int(ncur as i64),
                ]);
                let n = it_ref.borrow_mut().next().unwrap_or(0);
                if n != 0 {
                    let ch = c.rd(EXT + 0x3c, 4);
                    wr(c, n + 0x48, n + 0x800, 8);
                    wr(
                        c,
                        n + 0x800 + 0x110,
                        if ch == 6 || ch == 8 || ch == 12 {
                            ch
                        } else {
                            2
                        },
                        4,
                    );
                }
                Some(n)
            }),
        );
    }
    {
        let calls_ref = Rc::clone(&calls);
        extra.insert(
            CLOSE,
            Box::new(move |c: &mut Cpu| {
                calls_ref.borrow_mut().push(vec![
                    "close".to_string(),
                    py_int(c.x[0] as i64),
                    py_int(c.x[1] as i64),
                    py_int(c.x[2] as i64),
                    py_int(c.rd(EXT + 0x3c, 4) as i64),
                ]);
                None
            }),
        );
    }
    let mut cpu = make_with_props(code, hook, &props, &calls, extra);
    let f = [(0x148, EXT), (0x150, CLI), (0x158, EXEC)];
    for (k, v) in f {
        wr(&mut cpu, SELF + k, v, 8);
    }
    for (k, v) in fields {
        wr(&mut cpu, SELF + *k, *v, 8);
    }
    wr(&mut cpu, EXEC + 0x48, WRAP, 8);
    wr(&mut cpu, WRAP + 0x110, cur, 4);
    wr(&mut cpu, EXT + 0x3c, cur, 4);
    wr(&mut cpu, EXT + 0x24, 0, 4);
    wr(&mut cpu, EXT + 0x44, 0, 4);
    wr(&mut cpu, CLI + 8, 0, 1);
    FramesEnv { cpu, props, calls }
}

/// 复刻 `run_hook_ac4.py` 行 309–316。
fn frame(
    env: &mut FramesEnv,
    code: &Code,
    covered: &mut std::collections::BTreeSet<u64>,
    v: Option<&str>,
    st: Option<&str>,
    self_: u64,
) -> (bool, Vec<Vec<String>>) {
    {
        let mut p = env.props.borrow_mut();
        p.clear();
        p.insert(
            "debug.mio.dolby.ac4mc".to_string(),
            v.unwrap_or("").to_string(),
        );
        p.insert(
            "debug.mio.dolby.spat".to_string(),
            st.unwrap_or("").to_string(),
        );
    }
    let n0 = env.calls.borrow().len();
    env.cpu.x[0] = self_;
    env.cpu.x[8] = ORIGPC;
    let ok = run(&mut env.cpu, 16, covered) && env.cpu.x[30] == RET;
    let mine: Vec<Vec<String>> = env.calls.borrow()[n0..].to_vec();
    let first = mine
        .first()
        .map(|x| x.len() == 2 && x[0].as_str() == "orig" && x[1] == py_int(self_ as i64))
        .unwrap_or(false);
    (ok && first && !mine.is_empty(), mine)
}

fn group5_playback_switch(
    code: &Code,
    hook: &[u8],
    checks: &mut Vec<CheckResult>,
    covered: &mut std::collections::BTreeSet<u64>,
) {
    let vvals: Vec<Option<&str>> = vec![
        None,
        Some("bad"),
        Some("6"),
        Some("8"),
        Some("6f"),
        Some("8f"),
        Some("6,600,6ff"),
        Some("8,800,8ff"),
    ];
    let stvals: Vec<Option<&str>> = vec![None, Some("0"), Some("1"), Some("2"), Some("3")];
    let curs: Vec<u64> = vec![2, 6, 8];
    for v in &vvals {
        for st in &stvals {
            for cur in &curs {
                let mut env = frames_env(code, hook, *cur, &[NEW1], &[]);
                let want = want_of(*v, *st);
                let mut oks: Vec<bool> = Vec::new();
                let mut per: Vec<Vec<Vec<String>>> = Vec::new();
                for _ in 0..(SETTLE + 8) {
                    let (ok, mine) = frame(&mut env, code, covered, *v, *st, SELF);
                    oks.append(&mut vec![ok]);
                    per.push(mine);
                }
                let reopen: Vec<i64> = per
                    .iter()
                    .enumerate()
                    .filter(|(_, m)| m.iter().any(|x| x[0].as_str() == "open"))
                    .map(|(i, _)| i as i64)
                    .collect();
                let cb = env.calls.borrow();
                let logs: Vec<Vec<String>> = cb
                    .iter()
                    .filter(|x| x[0].as_str() == "log")
                    .cloned()
                    .collect();
                let all_oks = oks.iter().all(|x| *x);
                let good = if want == *cur as i64 {
                    all_oks
                        && reopen.is_empty()
                        && logs.is_empty()
                        && rd(&env.cpu, EXT + 0x44, 4) == 0
                        && rd(&env.cpu, SELF + 0x158, 8) == EXEC
                } else {
                    let m = &per[SETTLE as usize - 1];
                    let non_prop: Vec<&str> = m
                        .iter()
                        .filter(|x| x[0].as_str() != "prop")
                        .map(|x| x[0].as_str())
                        .collect();
                    let close_expected = vec![
                        "close".to_string(),
                        py_int(CLI as i64),
                        py_int(EXT as i64),
                        py_int(EXEC as i64),
                        py_int(want),
                    ];
                    let open_expected = vec![
                        "open".to_string(),
                        py_int(CLI as i64),
                        py_int(EXT as i64),
                        py_int(want),
                    ];
                    let expected_log = vec![
                        "log".to_string(),
                        "4".to_string(),
                        "DolbyFix".to_string(),
                        SW.to_string(),
                        py_int(*cur as i64),
                        py_int(want),
                        py_int(want),
                    ];
                    all_oks
                        && reopen == vec![SETTLE - 1]
                        && non_prop == vec!["orig", "close", "open", "log"]
                        && m.contains(&close_expected)
                        && m.contains(&open_expected)
                        && logs == vec![expected_log]
                        && rd(&env.cpu, SELF + 0x158, 8) == NEW1
                        && rd(&env.cpu, CLI + 8, 1) == 1
                        && rd(&env.cpu, EXT + 0x24, 4) == 1
                        && rd(&env.cpu, EXT + 0x44, 4) == 0
                        && rd(&env.cpu, EXT + 0x3c, 4) == want as u64
                };
                let name = format!(
                    "播放中：属性[{}] 标记[{}] 正在 {} 声道 -> {}",
                    v.map(|s| s.to_string())
                        .unwrap_or_else(|| "None".to_string()),
                    st.map(|s| s.to_string())
                        .unwrap_or_else(|| "None".to_string()),
                    cur,
                    if want == *cur as i64 {
                        "不动".to_string()
                    } else {
                        format!("第 {} 帧换成 {}", SETTLE, want)
                    }
                );
                let detail_calls: Vec<Vec<String>> = per[SETTLE as usize - 1]
                    .iter()
                    .filter(|x| x[0].as_str() != "prop")
                    .cloned()
                    .collect();
                let detail = format!(
                    "({}, {}, {})",
                    py_int_list(&reopen),
                    py_calls(&logs),
                    py_calls(&detail_calls)
                );
                checks.push(CheckResult {
                    name,
                    passed: good,
                    detail,
                });
            }
        }
    }
    // 来回切
    for k in [1i64, 3, SETTLE - 1, SETTLE] {
        let mut env = frames_env(code, hook, 2, &[NEW1], &[]);
        let mut opened: Vec<i64> = Vec::new();
        for i in 0..60i64 {
            let st = if (i / k) % 2 == 0 {
                Some("1")
            } else {
                Some("0")
            };
            let (_, mine) = frame(&mut env, code, covered, Some("6"), st, SELF);
            if mine.iter().any(|x| x[0].as_str() == "open") {
                opened.push(i);
            }
            if !opened.is_empty() {
                break;
            }
        }
        let name = format!(
            "来回切：每 {} 帧换一次标记 -> {}",
            k,
            if k >= SETTLE {
                format!("第 {} 帧换", SETTLE)
            } else {
                "不换".to_string()
            }
        );
        let expected = if k >= SETTLE {
            vec![SETTLE - 1]
        } else {
            Vec::new()
        };
        checks.push(CheckResult {
            name,
            passed: opened == expected,
            detail: py_int_list(&opened),
        });
    }
    // 要的声道中途从 6 变成 8
    {
        let mut env = frames_env(code, hook, 2, &[NEW1], &[]);
        let mut seq: Vec<&str> = vec!["6"; SETTLE as usize - 1];
        seq.extend(vec!["8"; SETTLE as usize]);
        let mut opened: Vec<i64> = Vec::new();
        for (i, v) in seq.iter().enumerate() {
            let (_, mine) = frame(&mut env, code, covered, Some(v), Some("1"), SELF);
            if mine.iter().any(|x| x[0].as_str() == "open") {
                opened.push(i as i64);
            }
        }
        checks.push(CheckResult {
            name: format!("要的声道中途变：重新数，8 声道连续 {} 帧才换", SETTLE),
            passed: opened == vec![2 * SETTLE - 2] && rd(&env.cpu, EXT + 0x3c, 4) == 8,
            detail: py_int_list(&opened),
        });
    }
    // 中途变回和现在一样：清零
    {
        let mut env = frames_env(code, hook, 2, &[NEW1], &[]);
        for _ in 0..(SETTLE - 1) {
            frame(&mut env, code, covered, Some("6"), Some("1"), SELF);
        }
        let mid = rd(&env.cpu, EXT + 0x44, 4);
        frame(&mut env, code, covered, Some("6"), Some("0"), SELF);
        checks.push(CheckResult {
            name: "中途变回现在的声道数：计数清零".to_string(),
            passed: mid == 6u64 | ((SETTLE as u64 - 1) << 8) && rd(&env.cpu, EXT + 0x44, 4) == 0,
            detail: py_hex(mid),
        });
    }
    // 打开失败
    for (opens, now) in [(&[0u64, NEW2][..], 2u64), (&[0u64, 0u64][..], 0u64)] {
        let mut env = frames_env(code, hook, 2, opens, &[]);
        let mut ok = true;
        for _ in 0..SETTLE {
            let (o, _) = frame(&mut env, code, covered, Some("6"), Some("1"), SELF);
            ok = o;
        }
        let cb = env.calls.borrow();
        let o: Vec<Vec<String>> = cb
            .iter()
            .filter(|x| x[0].as_str() == "open")
            .cloned()
            .collect();
        let logs: Vec<Vec<String>> = cb
            .iter()
            .filter(|x| x[0].as_str() == "log")
            .cloned()
            .collect();
        let expected_open = vec![
            vec![
                "open".to_string(),
                py_int(CLI as i64),
                py_int(EXT as i64),
                "6".to_string(),
            ],
            vec![
                "open".to_string(),
                py_int(CLI as i64),
                py_int(EXT as i64),
                "2".to_string(),
            ],
        ];
        let expected_log = vec![vec![
            "log".to_string(),
            "4".to_string(),
            "DolbyFix".to_string(),
            SW.to_string(),
            "2".to_string(),
            "6".to_string(),
            py_int(now as i64),
        ]];
        let good = ok
            && o == expected_open
            && logs == expected_log
            && rd(&env.cpu, SELF + 0x158, 8) == if now != 0 { NEW2 } else { 0 }
            && rd(&env.cpu, CLI + 8, 1) == if now != 0 { 1 } else { 0 }
            && rd(&env.cpu, EXT + 0x24, 4) == if now != 0 { 1 } else { 0 }
            && rd(&env.cpu, EXT + 0x3c, 4) == 2;
        drop(cb);
        let (after_ok, after_mine) = frame(&mut env, code, covered, Some("6"), Some("1"), SELF);
        let good = good
            && after_ok
            && (now != 0
                || after_mine
                    .iter()
                    .map(|x| x[0].as_str())
                    .collect::<Vec<&str>>()
                    == vec!["orig"]);
        let name = format!(
            "打开失败：{}",
            if now != 0 {
                "按原来的 2 声道重开"
            } else {
                "两次都失败，停在空的、之后只调原函数"
            }
        );
        checks.push(CheckResult {
            name,
            passed: good,
            detail: format!("({}, {})", py_calls(&o), py_calls(&logs)),
        });
    }
    // 结构不对就只调原函数
    let bad_fields: Vec<(&str, Vec<(u64, u64)>, u64)> = vec![
        ("C2 对象为空", vec![], 0),
        ("ext 为空", vec![(0x148, 0)], SELF),
        ("ext 没对齐", vec![(0x148, EXT + 4)], SELF),
        ("客户端为空", vec![(0x150, 0)], SELF),
        ("AC4EXEC 为空", vec![(0x158, 0)], SELF),
        ("AC4EXEC 没对齐", vec![(0x158, EXEC + 4)], SELF),
    ];
    for (bname, fields, self_) in &bad_fields {
        let mut env = frames_env(code, hook, 2, &[NEW1], fields);
        let mut res: Vec<(bool, Vec<Vec<String>>)> = Vec::new();
        for _ in 0..(SETTLE + 2) {
            res.push(frame(
                &mut env,
                code,
                covered,
                Some("6f"),
                Some("1"),
                *self_,
            ));
        }
        let good = res.iter().all(|r| {
            r.0 && r.1.iter().map(|x| x[0].as_str()).collect::<Vec<&str>>() == vec!["orig"]
        }) && rd(&env.cpu, EXT + 0x44, 4) == 0;
        checks.push(CheckResult {
            name: format!("播放中：{} -> 只调原函数", bname),
            passed: good,
            detail: py_calls(&res[0].1),
        });
    }
    for (bname, w) in [("包装层为空", 0u64), ("包装层没对齐", WRAP + 4)] {
        let mut env = frames_env(code, hook, 2, &[NEW1], &[]);
        wr(&mut env.cpu, EXEC + 0x48, w, 8);
        let mut res: Vec<(bool, Vec<Vec<String>>)> = Vec::new();
        for _ in 0..(SETTLE + 2) {
            res.push(frame(&mut env, code, covered, Some("6f"), Some("1"), SELF));
        }
        let good = res.iter().all(|r| {
            r.0 && r.1.iter().map(|x| x[0].as_str()).collect::<Vec<&str>>() == vec!["orig"]
        });
        checks.push(CheckResult {
            name: format!("播放中：{} -> 只调原函数", bname),
            passed: good,
            detail: py_calls(&res[0].1),
        });
    }
    // 5b. 播放中切换 2 <-> 12 与 6 <-> 12
    for (cur, v, st, want) in [
        (2u64, "12", "1", 12i64),
        (12, "12", "0", 2),
        (6, "12f", "0", 12),
        (12, "6f", "0", 6),
    ] {
        let mut env = frames_env(code, hook, cur, &[NEW1], &[]);
        let mut reopen: Vec<i64> = Vec::new();
        for i in 0..(SETTLE + 2) {
            let (_, mine) = frame(&mut env, code, covered, Some(v), Some(st), SELF);
            if mine.iter().any(|x| x[0].as_str() == "open") {
                reopen.push(i as i64);
            }
        }
        checks.push(CheckResult {
            name: format!("播放中 12 声道切换：{} -> {}", cur, want),
            passed: reopen == vec![SETTLE - 1] && rd(&env.cpu, EXT + 0x3c, 4) == want as u64,
            detail: py_int_list(&reopen),
        });
    }
}

// 分组 6：stub_chrange
// ---------------------------------------------------------------------------

fn group6_chrange(
    code: &Code,
    hook: &[u8],
    checks: &mut Vec<CheckResult>,
    covered: &mut std::collections::BTreeSet<u64>,
) {
    let FP: u64 = 0x7ffe8000;
    let calls: Rc<RefCell<Vec<Vec<String>>>> = Rc::new(RefCell::new(Vec::new()));
    let mut c = make(code, hook, &HashMap::new(), &calls, HashMap::new());
    c.x[29] = FP;
    let ok = run(&mut c, 28, covered);
    let rng: Vec<i64> = (0..4)
        .map(|i| rd(&c, FP - 0x70 + 4 * i, 4) as i64)
        .collect();
    let name = "IntfImpl 声道范围改为 [1, 12, 1, 1]".to_string();
    let detail = py_int_list(&rng);
    checks.push(CheckResult {
        name,
        passed: ok && rng == vec![1, 12, 1, 1],
        detail,
    });
}

// ---------------------------------------------------------------------------
// BitW / OAMD（复刻行 422–552）
// ---------------------------------------------------------------------------

struct BitW {
    bits: Vec<u8>,
}

impl BitW {
    fn new() -> Self {
        BitW { bits: Vec::new() }
    }
    fn put(&mut self, v: u64, n: usize) {
        for i in (0..n).rev() {
            let bit = if i < 64 { ((v >> i) & 1) as u8 } else { 0 };
            self.bits.push(bit);
        }
    }
    fn var(&mut self, v: u64, k: usize) {
        let mut chunks: Vec<u64> = Vec::new();
        let mut v = v;
        if k >= 64 {
            chunks.push(v);
        } else {
            loop {
                if v < (1u64 << k) {
                    chunks.push(v);
                    break;
                }
                chunks.push(v & ((1u64 << k) - 1));
                v = (v >> k) - 1;
            }
        }
        for (i, ch) in chunks.iter().rev().enumerate() {
            self.put(*ch, k);
            self.put(if i == chunks.len() - 1 { 0 } else { 1 }, 1);
        }
    }
    fn finish_bytes(&self) -> Vec<u8> {
        let mut bits = self.bits.clone();
        while bits.len() % 8 != 0 {
            bits.push(0);
        }
        let mut out = Vec::new();
        for i in (0..bits.len()).step_by(8) {
            let mut b = 0u8;
            for j in 0..8 {
                b = (b << 1) | bits[i + j];
            }
            out.push(b);
        }
        out
    }
}

fn wrap_oamd(payloads: &[(u64, Vec<u8>)]) -> Vec<u8> {
    let mut out = vec![(payloads.len() as u8 - 1)];
    for (oc, pl) in payloads {
        out.push(*oc as u8);
        out.push(((pl.len() >> 8) & 0xff) as u8);
        out.push((pl.len() & 0xff) as u8);
    }
    for (_, pl) in payloads {
        out.extend_from_slice(pl);
    }
    out
}

#[derive(Clone)]
struct OamdObj {
    act: bool,
    gf: u64,
    gcode: u64,
    prio_abs: bool,
    is_dyn: bool,
    x: u64,
    y: u64,
    z: i64,
    dist: bool,
    elev: bool,
    sm: u64,
    sp: u64,
    sp3: Vec<u64>,
    snap: bool,
}

impl Default for OamdObj {
    fn default() -> Self {
        OamdObj {
            act: true,
            gf: 0,
            gcode: 15,
            prio_abs: true,
            is_dyn: true,
            x: 0,
            y: 0,
            z: 0,
            dist: false,
            elev: true,
            sm: 0,
            sp: 10,
            sp3: vec![8, 8, 8],
            snap: false,
        }
    }
}

fn build_oamd_payload(
    oc: u64,
    dyn_only: bool,
    b_lfe: bool,
    flg4: u64,
    multi_bed: bool,
    lfe_only_bed: bool,
    std_bed: bool,
    mask10: u64,
    dyn_cnt: Option<u64>,
    alt: bool,
    extra_elem: bool,
    so_code: u64,
    nblk: u64,
    ramp_code: u64,
    ramp_ext_flag: u64,
    ramp_ext_val: u64,
    res_absent: bool,
    objs: &[OamdObj],
) -> Vec<u8> {
    let mut w = BitW::new();
    w.put(0, 2);
    if oc - 1 < 31 {
        w.put(oc - 1, 5);
    } else {
        w.put(31, 5);
        w.put(oc - 1 - 31, 7);
    }
    w.put(if dyn_only { 1 } else { 0 }, 1);
    if dyn_only {
        w.put(if b_lfe { 1 } else { 0 }, 1);
    } else {
        w.put(flg4, 4);
        if flg4 & 1 != 0 {
            w.put(0, 1);
            w.put(if multi_bed { 1 } else { 0 }, 1);
            if multi_bed {
                w.put(0, 3);
                w.put(1, 1);
            }
            w.put(if lfe_only_bed { 1 } else { 0 }, 1);
            if !lfe_only_bed {
                w.put(if std_bed { 1 } else { 0 }, 1);
                if std_bed {
                    w.put(mask10, 10);
                }
            }
        }
        if flg4 & 4 != 0 {
            let dc = (dyn_cnt.unwrap_or(1)) - 1;
            if dc < 31 {
                w.put(dc, 5);
            } else {
                w.put(31, 5);
                w.put(dc - 31, 7);
            }
        }
    }
    w.put(if alt { 1 } else { 0 }, 1);
    if alt {
        w.put(0, 4);
    }
    w.put(if extra_elem { 2 } else { 1 }, 4);
    if extra_elem {
        w.put(5, 4);
        w.var(16, 4);
        w.put(0, 17 * 8);
    }
    let mut ew = BitW::new();
    ew.put(0, 1);
    ew.put(so_code, 2);
    if so_code == 1 {
        ew.put(1, 2);
    } else if so_code == 2 {
        ew.put(3, 5);
    }
    ew.put(nblk - 1, 3);
    ew.put(0, 6);
    ew.put(ramp_code, 2);
    if ramp_code == 3 {
        ew.put(ramp_ext_flag, 1);
        ew.put(ramp_ext_val, if ramp_ext_flag != 0 { 4 } else { 11 });
    }
    ew.put(if res_absent { 1 } else { 0 }, 1);
    if !res_absent {
        ew.put(0, 5);
    }
    for o in objs {
        if !o.act {
            ew.put(1, 1);
            ew.put(0, 1);
            continue;
        }
        ew.put(0, 1);
        ew.put(o.gf, 2);
        if o.gf == 2 {
            ew.put(o.gcode, 6);
        }
        ew.put(if o.prio_abs { 1 } else { 0 }, 1);
        if !o.prio_abs {
            ew.put(7, 5);
        }
        if o.is_dyn {
            ew.put(o.x, 6);
            ew.put(o.y, 6);
            ew.put(if o.z >= 0 { 1 } else { 0 }, 1);
            ew.put(o.z.unsigned_abs() as u64, 4);
            ew.put(if o.dist { 1 } else { 0 }, 1);
            if o.dist {
                ew.put(2, 4);
            }
            ew.put(0, 3);
            ew.put(if o.elev { 1 } else { 0 }, 1);
            ew.put(o.sm, 2);
            if o.sm == 1 {
                ew.put(o.sp, 5);
            } else if o.sm == 2 {
                for sv in &o.sp3 {
                    ew.put(*sv, 5);
                }
            }
            ew.put(if o.snap { 1 } else { 0 }, 1);
            if o.snap {
                ew.put(0, 5);
            }
            ew.put(0, 1);
        }
        ew.put(0, 1);
    }
    let eb = ew.finish_bytes();
    w.put(1, 4);
    w.var((eb.len() as u64) - 1, 4);
    for b in &eb {
        w.put(*b as u64, 8);
    }
    w.finish_bytes()
}

// ---------------------------------------------------------------------------
// make_dec_env / run_dec（复刻行 554–589）
// ---------------------------------------------------------------------------

struct DecEnv {
    cpu: Cpu,
    calls: Rc<RefCell<Vec<Vec<String>>>>,
    /// 共享属性表（分组 10b 热切换时跨帧修改，prop stub 必须实时读到）
    props: Rc<RefCell<HashMap<String, String>>>,
    w: u64,
    h: u64,
    dyn_addr: u64,
    iob: u64,
    nso: u64,
    ctx_base: u64,
}

fn make_dec_env(
    code: &Code,
    hook: &[u8],
    oamd_bytes: &[u8],
    ns: u64,
    pcm_rows: Option<&[HashMap<u64, i64>]>,
    dec_ret: u64,
    oamd_sz_override: Option<u64>,
    props: &HashMap<String, String>,
) -> DecEnv {
    make_dec_env_with_props(
        code,
        hook,
        oamd_bytes,
        ns,
        pcm_rows,
        dec_ret,
        oamd_sz_override,
        Rc::new(RefCell::new(props.clone())),
    )
}

fn make_dec_env_with_props(
    code: &Code,
    hook: &[u8],
    oamd_bytes: &[u8],
    ns: u64,
    pcm_rows: Option<&[HashMap<u64, i64>]>,
    dec_ret: u64,
    oamd_sz_override: Option<u64>,
    props: Rc<RefCell<HashMap<String, String>>>,
) -> DecEnv {
    let mut calls: Rc<RefCell<Vec<Vec<String>>>> = Rc::new(RefCell::new(Vec::new()));
    let mut c = make_with_props(code, hook, &props, &calls, HashMap::new());
    let ctx_base = 0x100000u64;
    let framer = ctx_base + CTX_SZ;
    let w = 0x80000u64;
    let h = 0x90000u64;
    let dyn_addr = 0x91000u64;
    let iob = 0x92000u64;
    let nso = 0x93000u64;
    wr(&mut c, w + 0x110, 12, 4);
    wr(&mut c, w + 0x20, framer, 8);

    // st_dec
    let dec_ret_val = dec_ret;
    let pcm_rows_clone = pcm_rows.map(|r| r.to_vec());
    let calls_ref = Rc::clone(&calls);
    let dec = move |c: &mut Cpu| -> Option<u64> {
        calls_ref.borrow_mut().push(vec![
            "dec".to_string(),
            py_int(c.x[0] as i64),
            py_int(c.x[1] as i64),
            py_int(c.x[2] as i64),
            py_int(c.x[3] as i64),
        ]);
        if dec_ret_val != 0 {
            return Some(dec_ret_val);
        }
        wr(c, c.x[3], ns, 4);
        if let Some(rows) = &pcm_rows_clone {
            let pp = rd(c, c.x[2] + 0x18, 8);
            let base = rd(c, pp, 8);
            for (s_i, row) in rows.iter().enumerate() {
                for (ch_i, val) in row.iter() {
                    wr(
                        c,
                        base + ((s_i as u64) * 24 + *ch_i) * 2,
                        (*val & 0xffff) as u64,
                        2,
                    );
                }
            }
        }
        Some(0)
    };
    c.set_closure(DEC, Box::new(dec));

    // st_oamd
    let oamd_bytes_clone = oamd_bytes.to_vec();
    let calls_ref = Rc::clone(&calls);
    let oamd = move |c: &mut Cpu| -> Option<u64> {
        calls_ref.borrow_mut().push(vec![
            "oamd".to_string(),
            py_int(c.x[0] as i64),
            py_int(c.x[1] as i64),
        ]);
        let dst = rd(c, c.x[1], 8);
        put(c, dst, &oamd_bytes_clone);
        wr(
            c,
            c.x[1] + 8,
            oamd_sz_override.unwrap_or(oamd_bytes_clone.len() as u64),
            8,
        );
        None
    };
    c.set_closure(OAMD, Box::new(oamd));

    // st_procout
    let calls_ref2 = Rc::clone(&calls);
    let procout = move |c: &mut Cpu| -> Option<u64> {
        calls_ref2.borrow_mut().push(vec![
            "procout".to_string(),
            py_int(c.x[0] as i64),
            py_int(c.x[1] as i64),
            py_int(c.x[2] as i64),
        ]);
        Some(0x42)
    };
    c.set_closure(PROCOUT, Box::new(procout));

    DecEnv {
        cpu: c,
        calls,
        props,
        w,
        h,
        dyn_addr,
        iob,
        nso,
        ctx_base,
    }
}

fn run_dec(
    c: &mut Cpu,
    h: u64,
    dyn_addr: u64,
    iob: u64,
    nso: u64,
    w: u64,
    covered: &mut std::collections::BTreeSet<u64>,
) -> bool {
    c.x[0] = h;
    c.x[1] = dyn_addr;
    c.x[2] = iob;
    c.x[3] = nso;
    c.x[20] = w;
    run(c, 20, covered)
}

// ---------------------------------------------------------------------------
// 分组 7：dec_body
// ---------------------------------------------------------------------------

fn group7_dec(
    code: &Code,
    hook: &[u8],
    checks: &mut Vec<CheckResult>,
    covered: &mut std::collections::BTreeSet<u64>,
) {
    // 7a. 直通路径
    for (label, w_arg, ch_v, fr_v, dret) in [
        ("wrap=0", 0u64, 12i64, 1i64, 0u64),
        ("ch=6", 0x80000u64, 6i64, 1i64, 0u64),
        ("framer=0", 0x80000u64, 12i64, 0i64, 0u64),
        ("decode报错", 0x80000u64, 12i64, 1i64, 9u64),
    ] {
        let env = make_dec_env(code, hook, &[], 0, None, dret, None, &HashMap::new());
        let mut env = env;
        if w_arg != 0 {
            wr(&mut env.cpu, env.w + 0x110, ch_v as u64, 4);
            if fr_v == 0 {
                wr(&mut env.cpu, env.w + 0x20, 0, 8);
            }
        }
        let ok = run_dec(
            &mut env.cpu,
            env.h,
            env.dyn_addr,
            env.iob,
            env.nso,
            w_arg,
            covered,
        );
        let dec_calls: Vec<Vec<String>> = env
            .calls
            .borrow()
            .iter()
            .filter(|x| x[0] == "dec")
            .cloned()
            .collect();
        let name = format!("dec_body：{}", label);
        let detail = format!(
            "({}, {})",
            py_int((env.cpu.x[0] & 0xffffffff) as i64),
            py_calls(&env.calls.borrow())
        );
        checks.push(CheckResult {
            name,
            passed: ok && (env.cpu.x[0] & 0xffffffff) == dret && dec_calls.len() == 1,
            detail,
        });
    }

    // 7b. 退回双声道
    let ob_list: Vec<(&str, Vec<u8>)> = vec![
        ("空 OAMD", vec![]),
        ("头截断", vec![0x01, 0x01, 0x00, 0x05]),
        ("长度越界", vec![0x00, 0x01, 0x00, 0x20, 0x00, 0x00]),
        (
            "ISF 退回",
            wrap_oamd(&[(
                2,
                build_oamd_payload(
                    2,
                    false,
                    true,
                    2,
                    false,
                    false,
                    true,
                    0x0af,
                    None,
                    false,
                    false,
                    0,
                    1,
                    0,
                    1,
                    0,
                    true,
                    &[],
                ),
            )]),
        ),
        (
            "非标17bit床退回",
            wrap_oamd(&[(
                2,
                build_oamd_payload(
                    2,
                    false,
                    true,
                    1,
                    false,
                    false,
                    false,
                    0x0af,
                    None,
                    false,
                    false,
                    0,
                    1,
                    0,
                    1,
                    0,
                    true,
                    &[],
                ),
            )]),
        ),
        (
            "多块退回",
            wrap_oamd(&[(
                1,
                build_oamd_payload(
                    1,
                    true,
                    false,
                    0,
                    false,
                    false,
                    true,
                    0x0af,
                    None,
                    false,
                    false,
                    0,
                    2,
                    0,
                    1,
                    0,
                    true,
                    &[OamdObj {
                        act: true,
                        is_dyn: true,
                        x: 0,
                        y: 0,
                        z: 0,
                        ..Default::default()
                    }],
                ),
            )]),
        ),
        ("元素越界", vec![0x00, 0x24, 0x1f, 0xff]),
        ("载荷截断EOF", vec![0x3e]),
    ];
    for (label, ob) in &ob_list {
        let pcm_rows: Vec<HashMap<u64, i64>> = vec![
            {
                let mut m = HashMap::new();
                m.insert(0, 1234i64);
                m.insert(1, -567i64);
                m
            },
            {
                let mut m = HashMap::new();
                m.insert(0, 42i64);
                m.insert(1, 99i64);
                m
            },
        ];
        let mut env = make_dec_env(code, hook, ob, 2, Some(&pcm_rows), 0, None, &HashMap::new());
        let ok = run_dec(
            &mut env.cpu,
            env.h,
            env.dyn_addr,
            env.iob,
            env.nso,
            env.w,
            covered,
        );
        let o0 = rd(&env.cpu, env.ctx_base + CTX_OUT, 2) as i64;
        let o1 = rd(&env.cpu, env.ctx_base + CTX_OUT + 2, 2) as i64;
        let o2 = rd(&env.cpu, env.ctx_base + CTX_OUT + 4, 2) as i64;
        let name = format!("dec_body 退回：{}", label);
        let detail = format!("({}, {}, {})", py_int(o0), py_int(o1), py_int(o2));
        checks.push(CheckResult {
            name,
            passed: ok
                && (env.cpu.x[0] & 0xffffffff) == 0
                && o0 == 1234
                && o1 == (-567 & 0xffff)
                && o2 == 0,
            detail,
        });
    }

    // 7c. 床声道全覆盖
    let mut bed_objs: Vec<OamdObj> = Vec::new();
    for _ in 0..17 {
        bed_objs.push(OamdObj {
            act: true,
            is_dyn: false,
            gf: 0,
            prio_abs: false,
            ..Default::default()
        });
    }
    bed_objs.push(OamdObj {
        act: true,
        is_dyn: true,
        x: 31,
        y: 0,
        z: 0,
        gf: 1,
        ..Default::default()
    });
    let pl_bed = build_oamd_payload(
        18,
        false,
        true,
        5,
        true,
        false,
        true,
        0x3ff,
        Some(1),
        true,
        true,
        1,
        1,
        1,
        1,
        1,
        false,
        &bed_objs,
    );
    let row_bed: HashMap<u64, i64> = (0..17).map(|i| (i as u64, 4000i64)).collect();
    let pcm_rows = vec![row_bed.clone(), row_bed];
    let mut env = make_dec_env(
        code,
        hook,
        &wrap_oamd(&[(18, pl_bed)]),
        2,
        Some(&pcm_rows),
        0,
        None,
        &HashMap::new(),
    );
    let ok = run_dec(
        &mut env.cpu,
        env.h,
        env.dyn_addr,
        env.iob,
        env.nso,
        env.w,
        covered,
    );
    let fl = rd(&env.cpu, env.ctx_base + CTX_OUT, 2) as i64;
    let tfl = rd(&env.cpu, env.ctx_base + CTX_OUT + 8 * 2, 2) as i64;
    let name = "dec_body 床声道(含 Ltm/Rtm/Lw/Rw)：输出非零".to_string();
    let detail = format!("({}, {})", py_int(fl), py_int(tfl));
    checks.push(CheckResult {
        name,
        passed: ok && (env.cpu.x[0] & 0xffffffff) == 0 && fl > 4000 && tfl > 4000,
        detail,
    });

    // 7d. 动态 3D 对象
    let dyn_objs1: Vec<OamdObj> = vec![
        OamdObj {
            act: true,
            is_dyn: false,
            gf: 0,
            ..Default::default()
        },
        OamdObj {
            act: true,
            is_dyn: true,
            x: 0,
            y: 0,
            z: 0,
            gf: 2,
            gcode: 0,
            dist: true,
            snap: true,
            ..Default::default()
        },
        OamdObj {
            act: true,
            is_dyn: true,
            x: 62,
            y: 0,
            z: 0,
            gf: 2,
            gcode: 15,
            elev: false,
            ..Default::default()
        },
        OamdObj {
            act: true,
            is_dyn: true,
            x: 31,
            y: 31,
            z: 15,
            gf: 0,
            sm: 1,
            sp: 10,
            ..Default::default()
        },
        OamdObj {
            act: true,
            is_dyn: true,
            x: 45,
            y: 50,
            z: -5,
            gf: 0,
            sm: 2,
            sp3: vec![8, 8, 0],
            ..Default::default()
        },
        OamdObj {
            act: true,
            is_dyn: true,
            x: 15,
            y: 10,
            z: 5,
            gf: 2,
            gcode: 63,
            ..Default::default()
        },
        OamdObj {
            act: false,
            is_dyn: true,
            ..Default::default()
        },
        OamdObj {
            act: true,
            is_dyn: true,
            x: 0,
            y: 62,
            z: 0,
            gf: 0,
            sm: 1,
            sp: 0,
            ..Default::default()
        },
    ];
    let pl_dyn1 = build_oamd_payload(
        8, true, true, 0, false, false, true, 0x0af, None, false, false, 2, 1, 2, 1, 0, true,
        &dyn_objs1,
    );
    let rows_dyn: Vec<HashMap<u64, i64>> = vec![
        {
            let mut m = HashMap::new();
            m.insert(0, 1000i64);
            m.insert(1, 20000i64);
            m.insert(2, 8000i64);
            m.insert(3, 6000i64);
            m.insert(4, 5000i64);
            m.insert(7, 3000i64);
            m
        },
        {
            let mut m = HashMap::new();
            m.insert(0, 1000i64);
            m.insert(1, -20000i64);
            m.insert(2, 8000i64);
            m.insert(3, 6000i64);
            m.insert(4, 5000i64);
            m.insert(7, 3000i64);
            m
        },
        {
            let mut m = HashMap::new();
            m.insert(0, 1000i64);
            m.insert(1, 1000i64);
            m.insert(2, 1000i64);
            m.insert(3, 1000i64);
            m.insert(4, 1000i64);
            m.insert(7, 1000i64);
            m
        },
        {
            let mut m = HashMap::new();
            m.insert(0, 1000i64);
            m.insert(1, 1000i64);
            m.insert(2, 1000i64);
            m.insert(3, 1000i64);
            m.insert(4, 1000i64);
            m.insert(7, 1000i64);
            m
        },
    ];
    let mut env = make_dec_env(
        code,
        hook,
        &wrap_oamd(&[(8, pl_dyn1)]),
        4,
        Some(&rows_dyn),
        0,
        None,
        &HashMap::new(),
    );
    let ok1 = run_dec(
        &mut env.cpu,
        env.h,
        env.dyn_addr,
        env.iob,
        env.nso,
        env.w,
        covered,
    );
    let pk_pos = s16(rd(&env.cpu, env.ctx_base + CTX_OUT, 2));
    let pk_neg = s16(rd(&env.cpu, env.ctx_base + CTX_OUT + 24, 2));
    let name = "dec_body 动态对象+软限幅正负".to_string();
    let detail = format!("({}, {})", py_int(pk_pos), py_int(pk_neg));
    checks.push(CheckResult {
        name,
        passed: ok1 && 29491 < pk_pos && pk_pos < 32767 && -32767 < pk_neg && pk_neg < -29491,
        detail,
    });

    let cur_g = 3824u64;
    let g3: Vec<i64> = (0..12)
        .map(|k| rd(&env.cpu, env.ctx_base + cur_g + (3 * 12 + k) * 4, 4) as i64)
        .collect();
    let g4: Vec<i64> = (0..12)
        .map(|k| rd(&env.cpu, env.ctx_base + cur_g + (4 * 12 + k) * 4, 4) as i64)
        .collect();
    let name2 = "dec_body 扩散对象增益（查常量表跨页时地址算对）".to_string();
    let detail2 = format!("({}, {})", py_int_list(&g3), py_int_list(&g4));
    checks.push(CheckResult {
        name: name2,
        passed: ok1
            && g3 == vec![0, 0, 0, 0, 0, 0, 1097, 1097, 8153, 8153, 8153, 8153]
            && g4 == vec![0, 0, 0, 0, 5691, 11935, 4146, 8725, 0, 0, 0, 0],
        detail: detail2,
    });

    // 第2帧线性渐变
    let mut dyn_objs2 = dyn_objs1.clone();
    dyn_objs2[1] = OamdObj {
        act: true,
        is_dyn: true,
        x: 62,
        y: 0,
        z: 0,
        gf: 0,
        ..Default::default()
    };
    let pl_dyn2 = build_oamd_payload(
        8, true, true, 0, false, false, true, 0x0af, None, false, false, 2, 1, 3, 0, 2, true,
        &dyn_objs2,
    );
    set_oamd(&mut env.cpu, &wrap_oamd(&[(8, pl_dyn2)]), None);
    let ok2 = run_dec(
        &mut env.cpu,
        env.h,
        env.dyn_addr,
        env.iob,
        env.nso,
        env.w,
        covered,
    );
    let name3 = "dec_body 第2帧线性渐变(raw ramp=2)".to_string();
    checks.push(CheckResult {
        name: name3,
        passed: ok2 && (env.cpu.x[0] & 0xffffffff) == 0,
        detail: String::new(),
    });

    // 第3帧扩展对象
    let objs33: Vec<OamdObj> = vec![
        OamdObj {
            act: true,
            is_dyn: true,
            x: 0,
            y: 0,
            z: 0,
            gf: 0,
            ..Default::default()
        };
        33
    ];
    let pl_dyn3 = build_oamd_payload(
        33, true, false, 0, false, false, true, 0x0af, None, false, false, 2, 1, 3, 1, 0, true,
        &objs33,
    );
    set_oamd(&mut env.cpu, &wrap_oamd(&[(33, pl_dyn3)]), Some(4096));
    let ok3 = run_dec(
        &mut env.cpu,
        env.h,
        env.dyn_addr,
        env.iob,
        env.nso,
        env.w,
        covered,
    );
    let name4 = "dec_body 扩展对象数(oc=33)与 ramp_ext".to_string();
    checks.push(CheckResult {
        name: name4,
        passed: ok3 && (env.cpu.x[0] & 0xffffffff) == 0,
        detail: String::new(),
    });

    // lfe_only 床
    let objs_lfe: Vec<OamdObj> = {
        let mut v = vec![OamdObj {
            act: true,
            is_dyn: false,
            ..Default::default()
        }];
        v.extend(
            std::iter::repeat(OamdObj {
                act: false,
                ..Default::default()
            })
            .take(32),
        );
        v
    };
    let pl_bed2 = build_oamd_payload(
        33,
        false,
        true,
        5,
        false,
        true,
        true,
        0x0af,
        Some(32),
        false,
        false,
        0,
        1,
        0,
        1,
        0,
        true,
        &objs_lfe,
    );
    set_oamd(&mut env.cpu, &wrap_oamd(&[(33, pl_bed2)]), None);
    let ok4 = run_dec(
        &mut env.cpu,
        env.h,
        env.dyn_addr,
        env.iob,
        env.nso,
        env.w,
        covered,
    );
    let name5 = "dec_body lfe_only 床与扩展 dyn_cnt".to_string();
    checks.push(CheckResult {
        name: name5,
        passed: ok4 && (env.cpu.x[0] & 0xffffffff) == 0,
        detail: String::new(),
    });
}

fn set_oamd(c: &mut Cpu, b: &[u8], ov: Option<u64>) {
    let b_clone = b.to_vec();
    let f = move |cc: &mut Cpu| -> Option<u64> {
        let dst = rd(cc, cc.x[1], 8);
        put(cc, dst, &b_clone);
        wr(cc, cc.x[1] + 8, ov.unwrap_or(b_clone.len() as u64), 8);
        None
    };
    c.set_closure(OAMD, Box::new(f));
}

// ---------------------------------------------------------------------------
// 分组 8：out_body
// ---------------------------------------------------------------------------

fn run_out(
    code: &Code,
    hook: &[u8],
    ch: u64,
    ns: u64,
    skip: u64,
    fade: u64,
    has_exec: bool,
    has_wrap: bool,
    has_fr: bool,
    has_pcm: bool,
    covered: &mut std::collections::BTreeSet<u64>,
) -> (bool, Cpu, Rc<RefCell<Vec<Vec<String>>>>, u64, u64, u64) {
    let mut env = make_dec_env(code, hook, &[], 0, None, 0, None, &HashMap::new());
    let cl = 0x70000u64;
    let ex = 0x71000u64;
    let pcm = 0x72000u64;
    wr(&mut env.cpu, cl + 0xc, skip, 4);
    wr(&mut env.cpu, cl + 0x10, fade, 4);
    wr(&mut env.cpu, ex + 0x90, ch, 4);
    wr(&mut env.cpu, ex + 0x94, ns, 4);
    wr(&mut env.cpu, ex + 0x48, if has_wrap { env.w } else { 0 }, 8);
    if !has_fr {
        wr(&mut env.cpu, env.w + 0x20, 0, 8);
    }
    let n = std::cmp::min(std::cmp::max(ns as i64, 0) as u64, 300);
    for i in 0..(n * 12) {
        wr(&mut env.cpu, env.ctx_base + CTX_OUT + i * 2, 1000, 2);
    }
    env.cpu.x[0] = cl;
    env.cpu.x[1] = if has_exec { ex } else { 0 };
    env.cpu.x[2] = if has_pcm { pcm } else { 0 };
    let ok = run(&mut env.cpu, 24, covered);
    (ok, env.cpu, env.calls, cl, ex, pcm)
}

fn group8_out(
    code: &Code,
    hook: &[u8],
    checks: &mut Vec<CheckResult>,
    covered: &mut std::collections::BTreeSet<u64>,
) {
    for (label, want_ret, ch, ns) in [
        ("exec=0 直通", 0x42u64, 12u64, 4u64),
        ("ch=6 直通", 0x42u64, 6u64, 4u64),
        ("ns=0 返回0", 0u64, 12u64, 0u64),
        ("pcm=0 返回0", 0u64, 12u64, 4u64),
        ("wrap=0 清零", 0u64, 12u64, 2u64),
        ("framer=0 清零", 0u64, 12u64, 2u64),
    ] {
        let (ok, c, calls, _cl, _ex, _pcm) = run_out(
            code,
            hook,
            ch,
            ns,
            0,
            0,
            !label.contains("exec=0"),
            !label.contains("wrap=0"),
            !label.contains("framer=0"),
            !label.contains("pcm=0"),
            covered,
        );
        let name = format!("out_body：{}", label);
        let detail = format!(
            "({}, {})",
            py_int((c.x[0] & 0xffffffff) as i64),
            py_calls(&calls.borrow())
        );
        checks.push(CheckResult {
            name,
            passed: ok && (c.x[0] & 0xffffffff) == want_ret,
            detail,
        });
    }
    // 正常复制
    let (ok, c, _calls, _cl, ex, pcm) =
        run_out(code, hook, 12, 3, 0, 0, true, true, true, true, covered);
    let name = "out_body：正常复制 12 声道".to_string();
    checks.push(CheckResult {
        name,
        passed: ok
            && (c.x[0] & 0xffffffff) == 0
            && rd(&c, ex, 4) == 12
            && rd(&c, pcm, 2) == 1000
            && rd(&c, pcm + 3 * 24 - 2, 2) == 1000,
        detail: String::new(),
    });
    // 整帧跳过
    let (ok, c, _calls, cl, _ex, pcm) =
        run_out(code, hook, 12, 4, 10, 1, true, true, true, true, covered);
    let name = "out_body：整帧跳过静音".to_string();
    checks.push(CheckResult {
        name,
        passed: ok && (c.x[0] & 0xffffffff) == 0 && rd(&c, cl + 0xc, 4) == 6 && rd(&c, pcm, 2) == 0,
        detail: String::new(),
    });
    // 部分跳过+短淡入
    let (ok, c, _calls, cl, _ex, pcm) =
        run_out(code, hook, 12, 6, 2, 1, true, true, true, true, covered);
    let name = "out_body：部分跳过+短淡入".to_string();
    checks.push(CheckResult {
        name,
        passed: ok
            && (c.x[0] & 0xffffffff) == 0
            && rd(&c, cl + 0xc, 4) == 0
            && rd(&c, cl + 0x10, 4) == 0
            && rd(&c, pcm, 2) == 0
            && rd(&c, pcm + 2 * 24, 2) == 0
            && rd(&c, pcm + 4 * 24, 2) == 500,
        detail: String::new(),
    });
    // 长淡入
    let (ok, c, _calls, _cl, _ex, pcm) =
        run_out(code, hook, 12, 260, 0, 1, true, true, true, true, covered);
    let name = "out_body：长淡入(flen=256)".to_string();
    checks.push(CheckResult {
        name,
        passed: ok
            && (c.x[0] & 0xffffffff) == 0
            && rd(&c, pcm, 2) == 0
            && rd(&c, pcm + 128 * 24, 2) == 500
            && rd(&c, pcm + 259 * 24, 2) == 1000,
        detail: String::new(),
    });
}

// ---------------------------------------------------------------------------
// 分组 9：第一帧定声道
// ---------------------------------------------------------------------------

const OUT_CH: u64 = 8;
const HAS_OBJ: u64 = 12;
const TUNE_MODE: u64 = 16;
const TUNE_CNT: u64 = 20;
const EQ_Z: u64 = 48;

fn group9_first_frame(
    code: &Code,
    hook: &[u8],
    pl_dyn1: &[u8],
    isf: &[u8],
    checks: &mut Vec<CheckResult>,
    covered: &mut std::collections::BTreeSet<u64>,
) {
    let ims_oamd: Vec<u8> = hex_to_bytes("0002000c0211004426000ff108602000");
    let obj = wrap_oamd(&[(8, pl_dyn1.to_vec())]);
    let cases: Vec<(Option<&str>, &str, Vec<Vec<u8>>, i64)> = vec![
        (
            None,
            "IMS（只有 L/R 床）",
            vec![ims_oamd.clone(), obj.clone()],
            0,
        ),
        (None, "没有 OAMD", vec![vec![], obj.clone()], 0),
        (
            None,
            "有对象",
            vec![obj.clone(), ims_oamd.clone(), vec![]],
            1,
        ),
        (
            None,
            "OAMD 载荷长度 0",
            vec![hex_to_bytes("00010000"), obj.clone()],
            0,
        ),
        (None, "解不出（ISF）", vec![isf.to_vec(), obj.clone()], 0),
        (
            Some("1"),
            "AC4_IMS=1：IMS",
            vec![ims_oamd.clone(), obj.clone()],
            0,
        ),
        (
            Some("1"),
            "AC4_IMS=1：没有 OAMD",
            vec![vec![], obj.clone()],
            0,
        ),
        (Some("1"), "AC4_IMS=1：有对象", vec![obj.clone(), vec![]], 1),
        (
            Some("0"),
            "AC4_IMS=0：IMS",
            vec![ims_oamd.clone(), obj.clone()],
            0,
        ),
        (
            Some("10"),
            "AC4_IMS 不是一位数：IMS",
            vec![ims_oamd.clone(), obj.clone()],
            0,
        ),
    ];
    for (ims, label, seq, obj_flag) in &cases {
        let want = if *obj_flag == 1 || ims.map(|s| s == "1").unwrap_or(false) {
            12
        } else {
            2
        };
        let mut props: HashMap<String, String> = HashMap::new();
        if let Some(s) = ims {
            props.insert("debug.mio.dolby.ac4ims".to_string(), s.to_string());
        }
        let pcm_rows: Vec<HashMap<u64, i64>> = vec![
            {
                let mut m = HashMap::new();
                m.insert(0, 1234i64);
                m.insert(1, -567i64);
                m
            },
            {
                let mut m = HashMap::new();
                m.insert(0, 42i64);
                m.insert(1, 99i64);
                m
            },
        ];
        let mut env = make_dec_env(code, hook, &seq[0], 2, Some(&pcm_rows), 0, None, &props);
        LOGARGS.with(|l| l.borrow_mut().clear());
        let _ = run_dec(
            &mut env.cpu,
            env.h,
            env.dyn_addr,
            env.iob,
            env.nso,
            env.w,
            covered,
        );
        let first = rd(&env.cpu, env.ctx_base + OUT_CH, 4) as i64;
        let o: Vec<i64> = (0..12)
            .map(|k| rd(&env.cpu, env.ctx_base + CTX_OUT + 2 * k, 2) as i64)
            .collect();
        let asked: Vec<String> = env
            .calls
            .borrow()
            .iter()
            .filter(|x| x[0] == "prop")
            .map(|x| x[1].clone())
            .collect();
        for ob in seq.iter().skip(1) {
            set_oamd(&mut env.cpu, ob, None);
            let _ = run_dec(
                &mut env.cpu,
                env.h,
                env.dyn_addr,
                env.iob,
                env.nso,
                env.w,
                covered,
            );
        }
        let logs: Vec<String> = env
            .calls
            .borrow()
            .iter()
            .filter(|x| x[0] == "log")
            .map(|x| x[3].clone())
            .collect();
        // Python `logs = [x[3] for x in calls if x[0] == 'log']` 取的是 log stub 记录的格式串本身
        let want_log = "AC4 first frame: %u ch, objects %d".to_string();
        let args: Vec<Vec<u64>> =
            LOGARGS.with(|l| l.borrow().iter().map(|a| a[..2].to_vec()).collect());
        let want_asked = if *obj_flag == 1 {
            vec![]
        } else {
            vec![
                "debug.mio.dolby.ac4ims".to_string(),
                "debug.mio.dolby.ac4tune".to_string(),
            ]
        };
        let name = format!("第一帧定声道：{} -> {} 声道，之后不变", label, want);
        let args_repr = format!(
            "[{}]",
            args.iter()
                .map(|a| py_int_list(&a.iter().map(|&v| v as i64).collect::<Vec<_>>()))
                .collect::<Vec<_>>()
                .join(", ")
        );
        let detail = format!(
            "({}, {}, {}, {}, {}, {})",
            py_int(first),
            py_int(rd(&env.cpu, env.ctx_base + OUT_CH, 4) as i64),
            py_str_list(&logs),
            args_repr,
            py_str_list(&asked),
            py_int_list(&o)
        );
        let o_expected: Vec<i64> = {
            let mut v = vec![1234, (-567 & 0xffff) as i64];
            v.extend(std::iter::repeat(0).take(10));
            v
        };
        checks.push(CheckResult {
            name,
            passed: first == want
                && rd(&env.cpu, env.ctx_base + OUT_CH, 4) as i64 == want
                && logs == vec![want_log]
                && args == vec![vec![want as u64, *obj_flag as u64]]
                && asked == want_asked
                && (*obj_flag == 1 || o == o_expected),
            detail,
        });
    }
}

// ---------------------------------------------------------------------------
// 分组 9b：run_out2
// ---------------------------------------------------------------------------

fn run_out2(
    code: &Code,
    hook: &[u8],
    out_ch: u64,
    ns: u64,
    skip: u64,
    fade: u64,
    ext_ok: bool,
    covered: &mut std::collections::BTreeSet<u64>,
) -> (bool, Cpu, Vec<i64>, u64, u64, u64) {
    let mut env = make_dec_env(code, hook, &[], 0, None, 0, None, &HashMap::new());
    let cl = 0x70000u64;
    let ex = 0x71000u64;
    let pcm = 0x72000u64;
    let extx = 0x73000u64;
    wr(&mut env.cpu, cl + 0xc, skip, 4);
    wr(&mut env.cpu, cl + 0x10, fade, 4);
    wr(&mut env.cpu, ex + 0x90, 12, 4);
    wr(&mut env.cpu, ex + 0x94, ns, 4);
    wr(&mut env.cpu, ex + 0x48, env.w, 8);
    wr(&mut env.cpu, extx + 0x38, 12, 4);
    wr(&mut env.cpu, env.ctx_base + OUT_CH, out_ch, 4);
    for s in 0..ns {
        for k in 0..12u64 {
            wr(
                &mut env.cpu,
                env.ctx_base + CTX_OUT + (s * 12 + k) * 2,
                100 * (s + 1) + k,
                2,
            );
        }
    }
    for i in 0..(ns * 12 + 8) {
        wr(&mut env.cpu, pcm + 2 * i, 0x7777, 2);
    }
    env.cpu.x[0] = cl;
    env.cpu.x[1] = ex;
    env.cpu.x[2] = pcm;
    env.cpu.x[3] = 0xbad;
    env.cpu.x[19] = if ext_ok { extx } else { extx + 4 };
    let ok = run(&mut env.cpu, 24, covered);
    let pcm_vals: Vec<i64> = (0..(ns * 12 + 2))
        .map(|i| rd(&env.cpu, pcm + 2 * i, 2) as i64)
        .collect();
    (ok, env.cpu, pcm_vals, ex, extx, cl)
}

fn group9b_out2(
    code: &Code,
    hook: &[u8],
    checks: &mut Vec<CheckResult>,
    covered: &mut std::collections::BTreeSet<u64>,
) {
    let (ok, c, pcm, ex, extx, _cl) = run_out2(code, hook, 2, 3, 0, 0, true, covered);
    let name = "out_body 2 声道：只交前左右，告诉 C2 是 2 声道".to_string();
    let detail = format!(
        "({}, {}, {})",
        py_int_list(&pcm[..8.min(pcm.len())]),
        py_int(rd(&c, ex, 4) as i64),
        py_int(rd(&c, extx + 0x38, 4) as i64)
    );
    checks.push(CheckResult {
        name,
        passed: ok
            && (c.x[0] & 0xffffffff) == 0
            && rd(&c, ex, 4) == 2
            && rd(&c, extx + 0x38, 4) == 2
            && pcm[..6] == [100, 101, 200, 201, 300, 301]
            && pcm[6] == 0x7777,
        detail,
    });

    let (ok, c, pcm, ex, extx, _cl) = run_out2(code, hook, 12, 3, 0, 0, true, covered);
    let name = "out_body 12 声道：照旧".to_string();
    checks.push(CheckResult {
        name,
        passed: ok
            && rd(&c, ex, 4) == 12
            && rd(&c, extx + 0x38, 4) == 12
            && pcm[..13]
                == [
                    100, 101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111, 200,
                ],
        detail: String::new(),
    });

    let (ok, c, _pcm, ex, extx, _cl) = run_out2(code, hook, 0, 3, 0, 0, true, covered);
    let name = "out_body 还没定（第一帧解码出错）：照旧 12".to_string();
    checks.push(CheckResult {
        name,
        passed: ok && rd(&c, ex, 4) == 12 && rd(&c, extx + 0x38, 4) == 12,
        detail: String::new(),
    });

    let (ok, c, pcm, ex, _extx, _cl) = run_out2(code, hook, 2, 3, 0, 0, false, covered);
    let name = "out_body 2 声道但 ext 认不出：照旧 12，不写 ext".to_string();
    checks.push(CheckResult {
        name,
        passed: ok
            && rd(&c, ex, 4) == 12
            && pcm[..13]
                == [
                    100, 101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111, 200,
                ],
        detail: String::new(),
    });

    let (ok, c, pcm, _ex, _extx, cl) = run_out2(code, hook, 2, 4, 10, 1, true, covered);
    let name = "out_body 2 声道整帧跳过：只清 2 声道那么多".to_string();
    let detail = py_int_list(&pcm[..10.min(pcm.len())]);
    checks.push(CheckResult {
        name,
        passed: ok && pcm[..8] == [0; 8] && pcm[8] == 0x7777 && rd(&c, cl + 0xc, 4) == 6,
        detail,
    });

    let (ok, c, pcm, _ex, _extx, cl) = run_out2(code, hook, 2, 6, 2, 1, true, covered);
    let name = "out_body 2 声道部分跳过+淡入".to_string();
    let detail = py_int_list(&pcm[..14.min(pcm.len())]);
    checks.push(CheckResult {
        name,
        passed: ok
            && pcm[..4] == [0; 4]
            && pcm[4..6] == [0, 0]
            && pcm[6..8] == [400 / 4, 401 / 4]
            && pcm[12] == 0x7777
            && rd(&c, cl + 0xc, 4) == 0
            && rd(&c, cl + 0x10, 4) == 0,
        detail,
    });
}

// ---------------------------------------------------------------------------
// 分组 10：ac4tune
// ---------------------------------------------------------------------------

const TUNE_BQ: [[[i64; 5]; 2]; 3] = [
    [
        [536914812, -1054179066, 517548256, 528358889, -260030172],
        [265064826, -508547880, 244852449, 508547880, -241481818],
    ],
    [
        [637847549, -1252010166, 614531283, 527984297, -259672331],
        [264135618, -506062731, 243289816, 506062731, -238989977],
    ],
    [
        [758521736, -1487648746, 729603993, 527858858, -259550313],
        [263502508, -505809833, 243621033, 505809833, -238688085],
    ],
];

fn ref_soft_limit(v: i64) -> i64 {
    let mut av = v.abs();
    if av > 29491 {
        let d = av - 29491;
        av = 29491 + (3276 * d) / (d + 3276);
        if v < 0 { -av } else { av }
    } else {
        v
    }
}

fn ref_biquad_float(samples: &[i64], mode: usize) -> Vec<i64> {
    let mut z: [[f64; 2]; 2] = [[0.0, 0.0], [0.0, 0.0]];
    let mut out = Vec::new();
    for s in samples {
        let mut x = *s as f64;
        for st in 0..2 {
            let b = TUNE_BQ[mode - 1][st];
            let b0 = b[0] as f64 / (1i64 << 28) as f64;
            let b1 = b[1] as f64 / (1i64 << 28) as f64;
            let b2 = b[2] as f64 / (1i64 << 28) as f64;
            let na1 = b[3] as f64 / (1i64 << 28) as f64;
            let na2 = b[4] as f64 / (1i64 << 28) as f64;
            let y = b0 * x + z[st][0];
            z[st][0] = b1 * x + na1 * y + z[st][1];
            z[st][1] = b2 * x + na2 * y;
            x = y;
        }
        out.push(ref_soft_limit((x + 0.5).floor() as i64));
    }
    out
}

fn group10_ac4tune(
    code: &Code,
    hook: &[u8],
    checks: &mut Vec<CheckResult>,
    covered: &mut std::collections::BTreeSet<u64>,
) {
    let ism_oamd: Vec<u8> = hex_to_bytes("0002000c0211004426000ff108602000");
    // 10a. 三档预设
    let wave: Vec<i64> = (0..16)
        .map(|i| {
            let a = 4000.0 * (2.0 * std::f64::consts::PI * 120.0 * (i as f64) / 48000.0).sin();
            let b = 2000.0 * (2.0 * std::f64::consts::PI * 2000.0 * (i as f64) / 48000.0).sin();
            (a + b).round() as i64
        })
        .collect();
    for mode in 1..=3 {
        let rows: Vec<HashMap<u64, i64>> = wave
            .iter()
            .map(|v| {
                let mut m = HashMap::new();
                m.insert(0, *v);
                m.insert(1, -v);
                m
            })
            .collect();
        let mut props: HashMap<String, String> = HashMap::new();
        props.insert("debug.mio.dolby.ac4ims".to_string(), "0".to_string());
        props.insert("debug.mio.dolby.ac4tune".to_string(), mode.to_string());
        let mut env = make_dec_env(
            code,
            hook,
            &ism_oamd,
            wave.len() as u64,
            Some(&rows),
            0,
            None,
            &props,
        );
        let ok = run_dec(
            &mut env.cpu,
            env.h,
            env.dyn_addr,
            env.iob,
            env.nso,
            env.w,
            covered,
        );
        let got_l: Vec<i64> = (0..wave.len())
            .map(|s| s16(rd(&env.cpu, env.ctx_base + CTX_OUT + s as u64 * 24, 2)))
            .collect();
        let got_r: Vec<i64> = (0..wave.len())
            .map(|s| s16(rd(&env.cpu, env.ctx_base + CTX_OUT + s as u64 * 24 + 2, 2)))
            .collect();
        let exp_l = ref_biquad_float(&wave, mode);
        let exp_r = ref_biquad_float(&wave.iter().map(|v| -v).collect::<Vec<_>>(), mode);
        let err = std::cmp::max(
            got_l
                .iter()
                .zip(&exp_l)
                .map(|(a, b)| (a - b).abs())
                .max()
                .unwrap_or(0),
            got_r
                .iter()
                .zip(&exp_r)
                .map(|(a, b)| (a - b).abs())
                .max()
                .unwrap_or(0),
        );
        let tlogs: Vec<Vec<String>> = env
            .calls
            .borrow()
            .iter()
            .filter(|x| x[0] == "log" && x[3] == "AC4 tune: %u")
            .cloned()
            .collect();
        let name = format!(
            "ac4tune 档位 {}（2ch IMS）：与浮点参考误差 <= 1 LSB 且记录日志",
            mode
        );
        let detail = format!(
            "({}, {}, {}, {})",
            py_int(err),
            py_int_list(&got_l[..4.min(got_l.len())]),
            py_int_list(&exp_l[..4.min(exp_l.len())]),
            py_calls(&tlogs)
        );
        checks.push(CheckResult {
            name,
            passed: ok
                && err <= 1
                && rd(&env.cpu, env.ctx_base + TUNE_MODE, 4) as i64 == mode as i64
                && tlogs.len() == 1
                && tlogs[0][4].parse::<i64>().unwrap_or(-1) == mode as i64,
            detail,
        });
    }

    // 10b. IMS 实时热切换
    let props_live: Rc<RefCell<HashMap<String, String>>> = Rc::new(RefCell::new(HashMap::new()));
    props_live
        .borrow_mut()
        .insert("debug.mio.dolby.ac4ims".to_string(), "1".to_string());
    props_live
        .borrow_mut()
        .insert("debug.mio.dolby.ac4tune".to_string(), "0".to_string());
    let rows_hot: Vec<HashMap<u64, i64>> = vec![
        {
            let mut m = HashMap::new();
            m.insert(0, 18000i64);
            m.insert(1, -18000i64);
            m
        },
        {
            let mut m = HashMap::new();
            m.insert(0, -18000i64);
            m.insert(1, 18000i64);
            m
        },
    ];
    let mut env = make_dec_env_with_props(
        code,
        hook,
        &ism_oamd,
        2,
        Some(&rows_hot),
        0,
        None,
        Rc::clone(&props_live),
    );
    let mut ok = run_dec(
        &mut env.cpu,
        env.h,
        env.dyn_addr,
        env.iob,
        env.nso,
        env.w,
        covered,
    );
    let raw0: Vec<i64> = (0..12)
        .map(|k| s16(rd(&env.cpu, env.ctx_base + CTX_OUT + k as u64 * 2, 2)))
        .collect();
    props_live
        .borrow_mut()
        .insert("debug.mio.dolby.ac4tune".to_string(), "3".to_string());
    for _ in 0..11 {
        env.cpu.steps = 0;
        let r = run_dec(
            &mut env.cpu,
            env.h,
            env.dyn_addr,
            env.iob,
            env.nso,
            env.w,
            covered,
        );
        ok &= r;
    }
    let mid_mode = rd(&env.cpu, env.ctx_base + TUNE_MODE, 4) as i64;
    env.cpu.steps = 0;
    let r = run_dec(
        &mut env.cpu,
        env.h,
        env.dyn_addr,
        env.iob,
        env.nso,
        env.w,
        covered,
    );
    ok &= r;
    let hot3: Vec<i64> = (0..12)
        .map(|k| s16(rd(&env.cpu, env.ctx_base + CTX_OUT + k as u64 * 2, 2)))
        .collect();
    let hot3_n: Vec<i64> = (0..12)
        .map(|k| s16(rd(&env.cpu, env.ctx_base + CTX_OUT + 24 + k as u64 * 2, 2)))
        .collect();
    let z_nonzero = (0..8).any(|i| rd(&env.cpu, env.ctx_base + EQ_Z + i as u64 * 8, 8) != 0);
    props_live
        .borrow_mut()
        .insert("debug.mio.dolby.ac4tune".to_string(), "9".to_string());
    for _ in 0..12 {
        env.cpu.steps = 0;
        let r = run_dec(
            &mut env.cpu,
            env.h,
            env.dyn_addr,
            env.iob,
            env.nso,
            env.w,
            covered,
        );
        ok &= r;
    }
    let z_cleared = (0..8).all(|i| rd(&env.cpu, env.ctx_base + EQ_Z + i as u64 * 8, 8) == 0);
    let back0: Vec<i64> = (0..12)
        .map(|k| s16(rd(&env.cpu, env.ctx_base + CTX_OUT + k as u64 * 2, 2)))
        .collect();
    let tlogs: Vec<i64> = env
        .calls
        .borrow()
        .iter()
        .filter(|x| x[0] == "log" && x[3] == "AC4 tune: %u")
        .map(|x| x[4].parse::<i64>().unwrap_or(0))
        .collect();
    let name = "ac4tune IMS 实时热切换（0 -> 3 -> 非法值回 0、清状态、软限幅不反相）".to_string();
    let detail = format!(
        "({}, {}, {}, {}, {}, {})",
        py_int(mid_mode),
        py_bool(z_nonzero),
        py_bool(z_cleared),
        py_int_list(&hot3[..4.min(hot3.len())]),
        py_int_list(&hot3_n[..4.min(hot3_n.len())]),
        py_int_list(&tlogs)
    );
    checks.push(CheckResult {
        name,
        passed: ok
            && mid_mode == 0
            && z_nonzero
            && z_cleared
            && rd(&env.cpu, env.ctx_base + TUNE_MODE, 4) as i64 == 0
            && 29491 < hot3[0]
            && hot3[0] < 32767
            && -32767 < hot3[1]
            && hot3[1] < -29491
            && hot3[2..] == [0; 10]
            && -32767 < hot3_n[0]
            && hot3_n[0] < -29491
            && 29491 < hot3_n[1]
            && hot3_n[1] < 32767
            && back0 == raw0
            && tlogs == vec![3, 0],
        detail,
    });

    // 10c. A-JOC 不受 ac4tune 影响
    let rows_obj: Vec<HashMap<u64, i64>> = vec![{
        let mut m = HashMap::new();
        m.insert(0, 1000i64);
        m.insert(1, 4000i64);
        m.insert(2, 3000i64);
        m.insert(3, 2000i64);
        m.insert(4, 2000i64);
        m.insert(7, 1500i64);
        m
    }];
    let props0: HashMap<String, String> = {
        let mut m = HashMap::new();
        m.insert("debug.mio.dolby.ac4tune".to_string(), "0".to_string());
        m
    };
    let props3: HashMap<String, String> = {
        let mut m = HashMap::new();
        m.insert("debug.mio.dolby.ac4tune".to_string(), "3".to_string());
        m
    };
    let mut env0 = make_dec_env(
        code,
        hook,
        &wrap_oamd(&[(8, pl_dyn1_bytes())]),
        1,
        Some(&rows_obj),
        0,
        None,
        &props0,
    );
    let mut env3 = make_dec_env(
        code,
        hook,
        &wrap_oamd(&[(8, pl_dyn1_bytes())]),
        1,
        Some(&rows_obj),
        0,
        None,
        &props3,
    );
    let ok0 = run_dec(
        &mut env0.cpu,
        env0.h,
        env0.dyn_addr,
        env0.iob,
        env0.nso,
        env0.w,
        covered,
    );
    let ok3 = run_dec(
        &mut env3.cpu,
        env3.h,
        env3.dyn_addr,
        env3.iob,
        env3.nso,
        env3.w,
        covered,
    );
    let o0: Vec<i64> = (0..12)
        .map(|k| s16(rd(&env0.cpu, env0.ctx_base + CTX_OUT + k as u64 * 2, 2)))
        .collect();
    let o3: Vec<i64> = (0..12)
        .map(|k| s16(rd(&env3.cpu, env3.ctx_base + CTX_OUT + k as u64 * 2, 2)))
        .collect();
    let asked3: Vec<String> = env3
        .calls
        .borrow()
        .iter()
        .filter(|x| x[0] == "prop")
        .map(|x| x[1].clone())
        .collect();
    let name = "ac4tune 不作用于有对象的 A-JOC（档位 3 与 0 逐位一致且不查属性）".to_string();
    let detail = format!(
        "({}, {}, {})",
        py_int_list(&o0),
        py_int_list(&o3),
        py_str_list(&asked3)
    );
    checks.push(CheckResult {
        name,
        passed: ok0
            && ok3
            && o0 == o3
            && rd(&env3.cpu, env3.ctx_base + HAS_OBJ, 4) == 1
            && asked3.is_empty(),
        detail,
    });

    // 10d. !ok 路径 + 增益递增
    let step: Vec<i64> = vec![2000; 12];
    let mut peaks: Vec<i64> = Vec::new();
    for m in ["0", "1", "2", "3"] {
        let rows_step: Vec<HashMap<u64, i64>> = step
            .iter()
            .map(|v| {
                let mut mh = HashMap::new();
                mh.insert(0, *v);
                mh.insert(1, *v);
                mh
            })
            .collect();
        let mut props: HashMap<String, String> = HashMap::new();
        props.insert("debug.mio.dolby.ac4ims".to_string(), "1".to_string());
        props.insert("debug.mio.dolby.ac4tune".to_string(), m.to_string());
        let mut env = make_dec_env(
            code,
            hook,
            &[],
            step.len() as u64,
            Some(&rows_step),
            0,
            None,
            &props,
        );
        let ok = run_dec(
            &mut env.cpu,
            env.h,
            env.dyn_addr,
            env.iob,
            env.nso,
            env.w,
            covered,
        );
        let last = (step.len() - 1) as u64;
        let l_end = s16(rd(&env.cpu, env.ctx_base + CTX_OUT + last * 24, 2));
        let r_end = s16(rd(&env.cpu, env.ctx_base + CTX_OUT + last * 24 + 2, 2));
        let c2_end = s16(rd(&env.cpu, env.ctx_base + CTX_OUT + last * 24 + 4, 2));
        let name = format!("ac4tune !ok 路径 12ch 档位 {}：左右严格一致、空声道为 0", m);
        let detail = format!("({}, {}, {})", py_int(l_end), py_int(r_end), py_int(c2_end));
        checks.push(CheckResult {
            name,
            passed: ok && l_end == r_end && c2_end == 0,
            detail,
        });
        peaks.push(l_end);
    }
    let name = "ac4tune 增益严格递增（0 < 1 < 2 < 3）".to_string();
    let detail = py_int_list(&peaks);
    checks.push(CheckResult {
        name,
        passed: peaks[0] < peaks[1] && peaks[1] < peaks[2] && peaks[2] < peaks[3],
        detail,
    });
}

fn pl_dyn1_bytes() -> Vec<u8> {
    let dyn_objs1: Vec<OamdObj> = vec![
        OamdObj {
            act: true,
            is_dyn: false,
            gf: 0,
            ..Default::default()
        },
        OamdObj {
            act: true,
            is_dyn: true,
            x: 0,
            y: 0,
            z: 0,
            gf: 2,
            gcode: 0,
            dist: true,
            snap: true,
            ..Default::default()
        },
        OamdObj {
            act: true,
            is_dyn: true,
            x: 62,
            y: 0,
            z: 0,
            gf: 2,
            gcode: 15,
            elev: false,
            ..Default::default()
        },
        OamdObj {
            act: true,
            is_dyn: true,
            x: 31,
            y: 31,
            z: 15,
            gf: 0,
            sm: 1,
            sp: 10,
            ..Default::default()
        },
        OamdObj {
            act: true,
            is_dyn: true,
            x: 45,
            y: 50,
            z: -5,
            gf: 0,
            sm: 2,
            sp3: vec![8, 8, 0],
            ..Default::default()
        },
        OamdObj {
            act: true,
            is_dyn: true,
            x: 15,
            y: 10,
            z: 5,
            gf: 2,
            gcode: 63,
            ..Default::default()
        },
        OamdObj {
            act: false,
            is_dyn: true,
            ..Default::default()
        },
        OamdObj {
            act: true,
            is_dyn: true,
            x: 0,
            y: 62,
            z: 0,
            gf: 0,
            sm: 1,
            sp: 0,
            ..Default::default()
        },
    ];
    build_oamd_payload(
        8, true, true, 0, false, false, true, 0x0af, None, false, false, 2, 1, 2, 1, 0, true,
        &dyn_objs1,
    )
}

// ---------------------------------------------------------------------------
// 辅助
// ---------------------------------------------------------------------------

fn hex_to_bytes(s: &str) -> Vec<u8> {
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap_or(0))
        .collect()
}

// ---------------------------------------------------------------------------
// 主入口
// ---------------------------------------------------------------------------

/// 运行 B 段全部 check。`code` 为已反汇编的机器码，`hook` 为写入 AT 的原始字节。
fn run_checks(code: &Code, hook: &[u8]) -> Vec<CheckResult> {
    let mut checks: Vec<CheckResult> = Vec::new();
    let mut covered = std::collections::BTreeSet::new();

    group1_channels(code, hook, &mut checks, &mut covered);
    group23_mem_open(code, hook, &mut checks, &mut covered);
    group4_output_mode(code, hook, &mut checks, &mut covered);
    group5_playback_switch(code, hook, &mut checks, &mut covered);
    group6_chrange(code, hook, &mut checks, &mut covered);

    let pl_dyn1 = pl_dyn1_bytes();
    let isf = wrap_oamd(&[(
        2,
        build_oamd_payload(
            2,
            false,
            true,
            2,
            false,
            false,
            true,
            0x0af,
            None,
            false,
            false,
            0,
            1,
            0,
            1,
            0,
            true,
            &[],
        ),
    )]);

    group7_dec(code, hook, &mut checks, &mut covered);
    group8_out(code, hook, &mut checks, &mut covered);
    group9_first_frame(code, hook, &pl_dyn1, &isf, &mut checks, &mut covered);
    group9b_out2(code, hook, &mut checks, &mut covered);
    group10_ac4tune(code, hook, &mut checks, &mut covered);

    checks
}

/// 运行 B 段功能路径：内部调用 `load::load` 反汇编 `hook_bin`，再执行全部 check。
/// 缺 asset（load 失败）时返回 `Skipped`，不返回 `Err`。
pub fn run_functional(hook_bin: &[u8]) -> Result<RunOutcome, crate::a64sim::SimError> {
    let code = match crate::load::load(hook_bin, AT) {
        Ok(m) => m.into_iter().collect::<Code>(),
        Err(_) => return Ok(RunOutcome::Skipped("asset missing")),
    };
    if code.is_empty() {
        return Ok(RunOutcome::Skipped("asset missing"));
    }
    Ok(run_functional_with_code(&code, hook_bin))
}

/// 用已构造的 `code` 运行 B 段全部 check，返回结果。不调用 `load`，便于测试在无 NDK 环境直接喂入黄金反汇编。
pub fn run_functional_with_code(code: &Code, hook: &[u8]) -> RunOutcome {
    let checks = run_checks(code, hook);
    let failed = checks.iter().any(|c| !c.passed);
    if failed {
        RunOutcome::Failed(checks)
    } else {
        RunOutcome::Passed(checks)
    }
}

/// 小端读 4 字节；越界或切片未覆盖返回 `None`（A 段检查把越界当失败，不 panic）。
fn a_word(src: &dyn ByteSource, a: u64) -> Option<u32> {
    src.word(a)
}

/// 复刻 `patch/run_hook_ac4.py` 的 `branch_to`：带符号 26 位分支偏移。
fn a_branch_to(src: &dyn ByteSource, a: u64) -> Option<(u32, u64)> {
    let w = a_word(src, a)?;
    // AArch64 的 B/BL 立即数是 26 位（imm26 << 2），符号位在 bit 25。
    let off = (w & 0x03ff_ffff) << 2;
    let off = if off >> 27 != 0 {
        off.wrapping_sub(1 << 28)
    } else {
        off
    };
    Some((w >> 26, a.wrapping_add(off as u64)))
}

/// A 段 CLIENT 字表：指针表 128 字节、栈帧加大 0x40、栈上指针表挪到 sp+0x60。
const A_CLIENT: [(u64, u32); 7] = [
    (0x2cf548, 0x5280_1001),
    (0x2cf684, 0xd102_83ff),
    (0x2cfa08, 0x9102_83ff),
    (0x2cf728, 0x9101_83ed),
    (0x2cf72c, 0xa906_7fff),
    (0x2cf738, 0x9101_83ea),
    (0x2cf7b4, 0x9101_83ec),
];

/// 节目种类模拟基址与停止点（复刻 `run_hook_ac4.py` 的 `kind_of`）。
const KIND_BASE: u64 = 0x2d0e0c;
const KIND_STOP: u64 = 0x2d0e34;
const A_KINDS: [u64; 19] = [
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 31, 32, 40, 42, 0x200, 0xffffffff,
];

/// 在 `lib` 的 `0x2d0e0c..0x2d0e34` 小段真跑一遍，返回模拟结束时的 (w21, w3)。
/// 停止闭包复刻 Python 的 `{0x2d0e34: lambda c: got.update(...)}`。
fn kind_of(lib: &dyn ByteSource, cfg: u64) -> Result<(u64, u64), crate::a64sim::SimError> {
    let window = lib
        .bytes(KIND_BASE, (KIND_STOP - KIND_BASE) as usize)
        .ok_or_else(|| {
            crate::a64sim::SimError::BadInstruction(format!(
                "节目种类窗口 0x{KIND_BASE:x}..0x{KIND_STOP:x} 未被字节来源覆盖"
            ))
        })?;
    let code = crate::load::load(&window, KIND_BASE)
        .map(|m| m.into_iter().collect::<Code>())
        .map_err(|e| crate::a64sim::SimError::BadInstruction(e.to_string()))?;
    let mut cpu = Cpu::new(code, std::collections::HashMap::new());
    // 闭包要写回外层变量，必须共享同一个 Cell —— `Cell::clone` 只是复制值，
    // 用裸 Cell 会让模拟结果永远停在 (0, 0)。
    let w21 = std::rc::Rc::new(std::cell::Cell::new(0u64));
    let w3 = std::rc::Rc::new(std::cell::Cell::new(0u64));
    let w21_h = w21.clone();
    let w3_h = w3.clone();
    cpu.set_closure(
        KIND_STOP,
        Box::new(move |c: &mut Cpu| -> Option<u64> {
            w21_h.set(c.g("w21"));
            w3_h.set(c.g("w3"));
            None
        }),
    );
    cpu.p("x0", cfg as u128);
    cpu.run(KIND_BASE)?;
    Ok((w21.get(), w3.get()))
}

/// 运行 A 段完整性检查（纯字节比对 + 节目种类微型模拟），复刻
/// `patch/run_hook_ac4.py:50-90`。缺 HOOK/LIB/ORIG 时返回 `Skipped`，不返回 `Err`。
pub fn run_integrity(
    hook_bin: &[u8],
    lib_bin: &[u8],
    orig_bin: &[u8],
) -> Result<RunOutcome, crate::a64sim::SimError> {
    let lib = crate::slice::WholeBytes::new(lib_bin);
    let orig = crate::slice::WholeBytes::new(orig_bin);
    run_integrity_with(hook_bin, &lib, &orig)
}

/// A 段检查的公共实现：字节来源可换（整库 / 切片 fixture）。
///
/// 切片刻意保留「越界即失败」语义：切片没覆盖到的字节读出来是 `None`，
/// 对应检查项直接判失败（红灯），不会像缺 fixture 就 `return` 那样绿色空跑。
pub fn run_integrity_with(
    hook_bin: &[u8],
    lib: &dyn ByteSource,
    orig: &dyn ByteSource,
) -> Result<RunOutcome, crate::a64sim::SimError> {
    if hook_bin.is_empty() || lib.size() == 0 || orig.size() == 0 {
        return Ok(RunOutcome::Skipped("A 段 asset missing"));
    }
    // A 段的机码反汇编（入口槽、branch_to、节目种类模拟）依赖 NDK 的
    // llvm-objdump/llvm-objcopy；宿主机没有 NDK 时诚实跳过，CI 有 NDK 则全跑。
    let ndk_bin = crate::load::find_ndk_bin();
    let exe = crate::load::exe_suffix(&ndk_bin);
    if !std::path::Path::new(&ndk_bin)
        .join(format!("llvm-objdump{exe}"))
        .exists()
    {
        return Ok(RunOutcome::Skipped("NDK llvm-objdump/objcopy unavailable"));
    }
    let mut checks = Vec::new();
    let mut check = |name: &str, passed: bool, detail: String| {
        checks.push(CheckResult {
            name: name.to_string(),
            passed,
            detail,
        });
    };

    // 库里只改了该改的地方。
    // 整库来源：逐字节全文件比对；切片来源：fixture 记录的全文件差异集合
    //（生成器已在真库上做过同样的全文件比对并断言其等于期望的 21 个地址）。
    // 补丁代码区 [AT, AT+len(HOOK)) 内的差异不算「不该改的地方」。
    let hook_end = AT + hook_bin.len() as u64;
    let outside: Vec<u64> = lib
        .diff_addresses_outside(orig, AT, hook_end)
        .into_iter()
        .collect();
    let mut expected: Vec<u64> = vec![
        0x140, 0x148, 0x2cf234, 0x2cf3cc, 0x2cf4f0, 0x2cfeec, 0x2d017c, 0x2d04e0, 0x2d0af8,
        0x2d0dd8, 0x2d0e30, 0x2d24f8, 0x2d2514, 0x2d4578, 0x2cf548, 0x2cf684, 0x2cfa08, 0x2cf728,
        0x2cf72c, 0x2cf738, 0x2cf7b4,
    ];
    expected.sort_unstable();
    check(
        "改动只在这些位置",
        outside == expected,
        format!("{outside:?}"),
    );

    check(
        "指针表 128 字节、栈帧加大 0x40、栈上指针表挪到 sp+0x60",
        A_CLIENT
            .iter()
            .all(|(a, w)| a_word(lib, *a) == Some(*w)),
        format!("{A_CLIENT:?}"),
    );

    let seg = a_word(lib, 0x140);
    let expect_seg = AT + hook_bin.len() as u64 - 0x174_000;
    check(
        "代码段大小刚好包住补丁",
        seg == Some(expect_seg as u32),
        format!("{seg:?} vs {expect_seg}"),
    );

    for (a, kind, slot) in [
        (0x2d017c, 0x25u32, 0u64),
        (0x2d04e0, 0x25, 4),
        (0x2d0af8, 0x25, 8),
        (0x2cf234, 0x05, 12),
        (0x2d2514, 0x25, 16),
        (0x2d0dd8, 0x25, 20),
        (0x2cfeec, 0x25, 24),
        (0x2d4578, 0x25, 28),
    ] {
        let got = a_branch_to(lib, a);
        check(
            format!("0x{a:x} 跳到入口 +{slot}").as_str(),
            got == Some((kind, AT + slot)),
            format!("{got:?}"),
        );
    }

    let pats: [&[u8]; 3] = [b"debug.mio.dolby.", b"DolbyFix", b"AC4 multichannel"];
    let str_pos = pats
        .iter()
        .filter_map(|t| hook_bin.windows(t.len()).position(|w| w == *t))
        .min();
    let code = match str_pos {
        Some(p) => match crate::load::load(&hook_bin[..(p & !3)], AT) {
            Ok(m) => Some(m.into_iter().collect::<Code>()),
            Err(e) => {
                check("入口槽反汇编可用", false, format!("load 失败: {e}"));
                None
            }
        },
        None => {
            check("入口槽反汇编可用", false, "HOOK 里找不到 STR 标记".into());
            None
        }
    };

    for (a, slot) in [
        (0u64, "stub_qm"),
        (4, "stub_op"),
        (8, "stub_ep"),
        (12, "ac4_out_channels"),
        (16, "stub_pc"),
        (20, "stub_dec"),
        (24, "stub_out"),
        (28, "stub_chrange"),
    ] {
        let got = code
            .as_ref()
            .and_then(|m| m.get(&(AT + a)).map(|(op, _)| op.clone()));
        check(
            format!("入口 +{a} 是 {slot}").as_str(),
            got.as_deref() == Some("b"),
            format!("{got:?}"),
        );
    }

    let orig_words = [
        (0x2d2508, 0xf940_0288u32),
        (0x2d250c, 0xaa14_03e0),
        (0x2d2510, 0xf940_4d08),
        (0x2d2514, 0xd63f_0100),
    ]
    .iter()
    .map(|(a, w)| a_word(orig, *a) == Some(*w))
    .collect::<Vec<_>>();
    check(
        "0x2d2514 原来是调虚表 0x98（setPCMOutConfig）的 blr x8",
        orig_words.iter().all(|&b| b),
        format!("{orig_words:?}"),
    );

    check(
        "入口 +16 之后的 stub_pc 先 blr x8 再调检查",
        code.as_ref()
            .map(|m| m.values().any(|(op, ar)| op == "blr" && ar == "x8"))
            .unwrap_or(false),
        String::new(),
    );

    let o1 = a_branch_to(orig, 0x2d017c);
    let o2 = a_branch_to(orig, 0x2d04e0);
    check(
        "原来的两处 bl 都去 dlb_ac4dec_v2_query_mem",
        o1 == Some((0x25, QMEM)) && o2 == Some((0x25, QMEM)),
        format!("{o1:?} {o2:?}"),
    );

    check(
        "输出缓冲余量改成 53521",
        a_word(lib, 0x2d24f8) == Some(0x929a_2209)
            && a_word(orig, 0x2d24f8) == Some(0x9284_5b09),
        format!(
            "lib={:?} orig={:?}",
            a_word(lib, 0x2d24f8),
            a_word(orig, 0x2d24f8)
        ),
    );

    let table = [
        (TABLE + 4 * 0, 0x200u32),
        (TABLE + 4 * 1, 0x211),
        (TABLE + 4 * 2, 0x210),
    ]
    .iter()
    .map(|(a, w)| a_word(lib, *a) == Some(*w))
    .collect::<Vec<_>>();
    check(
        "原来的输出方式表没动",
        table.iter().all(|&b| b),
        format!("{table:?}"),
    );

    let b1 = a_branch_to(lib, 0x2cf3cc);
    let b2 = a_branch_to(lib, 0x2cf4f0);
    check(
        "原来的崩溃修复还在",
        b1 == Some((0x25, 0x2d1470)) && b2 == Some((0x25, 0x2d1400)),
        format!("{b1:?} {b2:?}"),
    );

    // 外层记“输入节目是哪一种”
    let kind_ok = orig.size() >= 0x2d0e68
        && lib.size() >= 0x2d0e68
        && a_word(orig, 0x2d0e30) == Some(0x5280_0035)
        && a_word(lib, 0x2d0e30) == Some(0x1100_0875)
        && lib.bytes(0x2d0e0c, 0x2d0e30 - 0x2d0e0c) == orig.bytes(0x2d0e0c, 0x2d0e30 - 0x2d0e0c)
        && lib.bytes(0x2d0e34, 0x2d0e68 - 0x2d0e34) == orig.bytes(0x2d0e34, 0x2d0e68 - 0x2d0e34);
    check(
        "节目种类：只改了 0x2d0e30 这一条（mov w21, #1 -> add w21, w3, #2）",
        kind_ok,
        String::new(),
    );

    let lib_kinds: Vec<(u64, u64)> = A_KINDS
        .iter()
        .map(|&v| kind_of(lib, v))
        .collect::<Result<_, crate::a64sim::SimError>>()?;
    let expect_lib: Vec<(u64, u64)> = A_KINDS
        .iter()
        .map(|&v| (if [0, 8, 10].contains(&v) { v + 2 } else { 0 }, v))
        .collect();
    check(
        "节目种类：对象 0、IMS 8 / 10 记成 2 / 10 / 12，别的都是 0；交给日志的值不变",
        lib_kinds == expect_lib,
        format!("{lib_kinds:?}"),
    );

    let orig_kinds: Vec<(u64, u64)> = A_KINDS
        .iter()
        .map(|&v| kind_of(orig, v))
        .collect::<Result<_, crate::a64sim::SimError>>()?;
    let expect_orig: Vec<(u64, u64)> = A_KINDS
        .iter()
        .map(|&v| (if [0, 8, 10].contains(&v) { 1 } else { 0 }, v))
        .collect();
    check(
        "节目种类：原来这三种都记成 1（初值也是 1，所以 IMS / 对象开头不打日志）",
        orig_kinds == expect_orig,
        format!("{orig_kinds:?}"),
    );

    check(
        "节目种类：后面只按零 / 非零用（ldr w9, [x20, #0x90]；cbz w9）",
        a_word(lib, 0x2d0f94) == Some(0xb940_9289)
            && a_word(lib, 0x2d0f98) == Some(0x3400_0129),
        format!(
            "{:?} {:?}",
            a_word(lib, 0x2d0f94),
            a_word(lib, 0x2d0f98)
        ),
    );

    let failed = checks.iter().any(|c| !c.passed);
    Ok(if failed {
        RunOutcome::Failed(checks)
    } else {
        RunOutcome::Passed(checks)
    })
}

/// 渲染为 TSV：`{name}\t{passed}\t{detail}`；Skipped 渲染 `# skipped: {reason}`。
pub fn render_tsv(result: &RunOutcome) -> String {
    let mut out = String::new();
    match result {
        RunOutcome::Skipped(reason) => {
            out.push_str(&format!("# skipped: {reason}\n"));
        }
        RunOutcome::Passed(checks) | RunOutcome::Failed(checks) => {
            for c in checks {
                out.push_str(&c.name);
                out.push('\t');
                out.push_str(if c.passed { "True" } else { "False" });
                out.push('\t');
                out.push_str(&c.detail);
                out.push('\n');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{RunOutcome, run_integrity};

    #[test]
    fn run_integrity_skips_without_hook_lib_or_orig() {
        let result = run_integrity(&[], &[], &[]);
        assert!(matches!(result, Ok(RunOutcome::Skipped(_))));
    }

    /// 本机有 A 段真实 fixture（`_realdevice_evidence/hook_verify_assets/`，gitignore）
    /// 时跑全量 A 段；fixture 不在（CI 等干净环境）时跳过，不报错。
    #[test]
    fn run_integrity_passes_on_real_fixtures_when_present() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .unwrap()
            .to_path_buf();
        let assets = root.join("_realdevice_evidence/hook_verify_assets");
        let lib = assets.join("libcodec2_soft_ac4dec_dolby.patched.so");
        let orig = assets.join("libcodec2_soft_ac4dec_dolby.orig.so");
        let hook = root.join("patch/out/hook_ac4.bin");
        if !lib.exists() || !orig.exists() || !hook.exists() {
            return; // fixture 不在本机：CI 无该资产，跳过
        }
        let lib_bin = std::fs::read(&lib).unwrap();
        let orig_bin = std::fs::read(&orig).unwrap();
        let hook_bin = std::fs::read(&hook).unwrap();
        let result = run_integrity(&hook_bin, &lib_bin, &orig_bin).unwrap();
        match result {
            RunOutcome::Passed(checks) => {
                assert!(!checks.is_empty());
                assert!(checks.iter().all(|c| c.passed), "A 段存在失败: {checks:?}");
            }
            RunOutcome::Skipped(reason) => {
                // fixture 在本机但没有 NDK（宿主机无 llvm-objdump）时诚实跳过。
                println!("A 段跳过：{reason}");
            }
            other => panic!("A 段应通过或跳过，实际: {other:?}"),
        }
    }
}
