//! Platform boundary for `audioinfo`.
//!
//! `Platform` isolates every OS-specific operation so `parsers` / `commands` /
//! `config` stay pure Rust and can be tested on a host with mock fixtures.
//! `HostPlatform` runs on any host (driven by the mock env vars that
//! `tests/test_audioinfo.py` compiles into the C helper); `AndroidPlatform`
//! delegates the Linux syscall layer to `unix` and adds bionic `property_get`
//! plus the deployed module paths.

use std::cell::{Cell, RefCell};
use std::fs;
use std::time::{Duration, Instant};

/// All path knobs, mirroring the `-D` compile-time macros of `audioinfo.c`.
/// On the host they come from environment variables of the same name.
#[derive(Clone, Debug)]
pub struct Config {
    pub socket_name: String,
    pub app_data: String,
    pub dumpsys: String,
    pub app_process: String,
    pub proc_root: String,
    pub logcat: String,
    pub logs_dir: String,
    pub setprop: String,
    pub hrir_sh: String,
    pub sh: String,
    pub module_conf: String,
    pub music: String,
}

impl Config {
    /// Build-time-equivalent defaults: C `-D` macros on the host parity build,
    /// deployed `dolby_tinglan_15t` module paths on Android.
    pub fn defaults() -> Self {
        #[cfg(target_os = "android")]
        {
            Self {
                socket_name: "dolby_pjz110_audioinfo".into(),
                app_data: "/data/user_de/0/org.lunaris.dolby".into(),
                dumpsys: "/system/bin/dumpsys".into(),
                app_process: "/system/bin/app_process".into(),
                proc_root: "/proc".into(),
                logcat: "/system/bin/logcat".into(),
                logs_dir: "/data/adb/dolby_tinglan_15t/logs".into(),
                setprop: "/system/bin/setprop".into(),
                hrir_sh: "/data/adb/modules/dolby_tinglan_15t/hrir.sh".into(),
                sh: "/system/bin/sh".into(),
                module_conf: "/data/adb/modules/dolby_tinglan_15t/config.conf".into(),
                music: "/storage/".into(),
            }
        }
        #[cfg(not(target_os = "android"))]
        {
            Self {
                socket_name: "dolby_pjz110_audioinfo".into(),
                app_data: "/data/user_de/0/org.lunaris.dolby".into(),
                dumpsys: "/system/bin/dumpsys".into(),
                app_process: "/system/bin/app_process".into(),
                proc_root: "/proc".into(),
                logcat: "/system/bin/logcat".into(),
                logs_dir: "/data/adb/dolby_pjz110_fix/logs".into(),
                setprop: "/system/bin/setprop".into(),
                hrir_sh: "/data/adb/modules/dolby_pjz110_fix/hrir.sh".into(),
                sh: "/system/bin/sh".into(),
                module_conf: "/data/adb/modules/dolby_pjz110_fix/config.conf".into(),
                music: "/storage/".into(),
            }
        }
    }

    /// Runtime env overrides of the same `-D` macro names, falling back to
    /// `defaults()`; this is the parity/mock contract shared with 2H-6-1.
    pub fn from_env() -> Self {
        let d = Self::defaults();
        let get = |k: &str, default: String| std::env::var(k).unwrap_or(default);
        Self {
            socket_name: get("SOCKET_NAME", d.socket_name),
            app_data: get("APP_DATA", d.app_data),
            dumpsys: get("DUMPSYS", d.dumpsys),
            app_process: get("APP_PROCESS", d.app_process),
            proc_root: get("PROC", d.proc_root),
            logcat: get("LOGCAT", d.logcat),
            logs_dir: get("LOGS_DIR", d.logs_dir),
            setprop: get("SETPROP", d.setprop),
            hrir_sh: get("HRIR_SH", d.hrir_sh),
            sh: get("SH", d.sh),
            module_conf: get("MODULE_CONF", d.module_conf),
            music: get("MUSIC", d.music),
        }
    }
}

/// Error type for platform operations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlatformError {
    Unavailable(&'static str),
    Io(String),
}

pub trait Platform {
    fn property_get(&self, name: &str) -> Option<String>;
    fn service_pid(&self, svc: &str) -> i32;
    fn dumpsys(&self, name: &str) -> Option<Vec<u8>>;
    fn logcat(&self, args: &[&str]) -> Option<Vec<u8>>;
    fn setprop(&self, name: &str, value: &str);
    fn run_sh(&self, args: &[&str], limit_ms: u64) -> Option<Vec<u8>>;
    fn run_app_process(
        &self,
        class: &str,
        args: &[&str],
        dex: &str,
        limit_ms: u64,
    ) -> Option<Vec<u8>>;
    fn spawn_bridge(&mut self, fd: i32, dex: &str);
    fn reap_bridge(&mut self, kill_old: bool);
    fn read_proc(&self, pid: u32, file: &str) -> Option<String>;
    fn proc_task_ids(&self, pid: u32) -> Vec<u32>;
    fn stat_owner(&self, path: &str) -> Option<u32>;
    fn stat_meta(&self, path: &str) -> Option<(u64, u64, i64, i64)>;
    fn fd_link(&self, pid: u32, fd: i32) -> Option<String>;
    fn fd_info_pos(&self, pid: u32, fd: i32) -> Option<i64>;
    fn open_audio_fd(&self, link: &str) -> Option<i32>;
    fn listen(&self) -> Result<i32, PlatformError>;
    fn accept(&self, listen_fd: i32) -> Option<i32>;
    fn peer_uid(&self, fd: i32) -> Option<u32>;
    fn set_timeouts(&self, fd: i32);
    fn recv_request(&self, fd: i32) -> Option<String>;
    fn send_all(&self, fd: i32, data: &[u8]) -> bool;
    fn send_fd(&self, fd: i32, payload: &[u8], pass_fd: i32) -> bool;
    fn close(&self, fd: i32);
}

/// Host implementation. On Unix it speaks the real abstract Unix socket,
/// `SO_PEERCRED`, `SCM_RIGHTS` and `fork/execve`; on non-Unix it is a stub.
pub struct HostPlatform {
    pub cfg: Config,
    bridge_pid: Cell<i32>,
    seen: RefCell<[(i64, i64, i64); 2]>,
}

impl HostPlatform {
    pub fn new(cfg: Config) -> Self {
        Self {
            cfg,
            bridge_pid: Cell::new(0),
            seen: RefCell::new([(0, 0, 0); 2]),
        }
    }

    pub fn seen_snapshot(&self) -> [(i64, i64, i64); 2] {
        *self.seen.borrow()
    }

    pub fn seen_update(&self, idx: usize, meta: (i64, i64, i64)) {
        self.seen.borrow_mut()[idx] = meta;
    }

    pub fn run_cmd(
        &self,
        argv: &[&str],
        limit_ms: u64,
        classpath: Option<&str>,
    ) -> Option<Vec<u8>> {
        #[cfg(unix)]
        {
            unix::run_cmd(argv, limit_ms, classpath)
        }
        #[cfg(not(unix))]
        {
            let _ = (argv, limit_ms);
            None
        }
    }

    pub fn prop_file_get(&self, name: &str) -> Option<String> {
        let pf = std::env::var("PROP_FILE").ok()?;
        let text = fs::read_to_string(pf).ok()?;
        let mut out = None;
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix(name) {
                if let Some(val) = rest.strip_prefix('=') {
                    out = Some(val.trim_end_matches(['\r', '\n']).to_string());
                }
            }
        }
        out
    }
}

impl Platform for HostPlatform {
    fn property_get(&self, name: &str) -> Option<String> {
        self.prop_file_get(name)
    }

    fn service_pid(&self, svc: &str) -> i32 {
        #[cfg(target_os = "android")]
        {
            let key = format!("init.svc_debug_pid.{svc}");
            let val = self.property_get(&key).unwrap_or_default();
            c_atoi(&val)
        }
        #[cfg(not(target_os = "android"))]
        {
            std::env::var(svc).map(|v| c_atoi(&v)).unwrap_or(0)
        }
    }

    fn dumpsys(&self, name: &str) -> Option<Vec<u8>> {
        let args = ["-t", "4", name];
        let mut argv = vec![self.cfg.dumpsys.as_str()];
        argv.extend_from_slice(&args);
        self.run_cmd(&argv, 5000, None)
    }

    fn logcat(&self, args: &[&str]) -> Option<Vec<u8>> {
        let mut argv = vec![self.cfg.logcat.as_str()];
        argv.extend_from_slice(args);
        self.run_cmd(&argv, 3000, None)
    }

    fn setprop(&self, name: &str, value: &str) {
        let argv = [self.cfg.setprop.as_str(), name, value];
        let _ = self.run_cmd(&argv, 3000, None);
    }

    fn run_sh(&self, args: &[&str], limit_ms: u64) -> Option<Vec<u8>> {
        let mut argv = vec![self.cfg.sh.as_str(), self.cfg.hrir_sh.as_str()];
        argv.extend_from_slice(args);
        self.run_cmd(&argv, limit_ms, None)
    }

    fn run_app_process(
        &self,
        class: &str,
        args: &[&str],
        dex: &str,
        limit_ms: u64,
    ) -> Option<Vec<u8>> {
        let mut argv = vec![self.cfg.app_process.as_str(), "/system/bin", class];
        argv.extend_from_slice(args);
        self.run_cmd(&argv, limit_ms, Some(dex))
    }

    fn spawn_bridge(&mut self, fd: i32, dex: &str) {
        #[cfg(unix)]
        {
            unix::spawn_bridge(&mut self.bridge_pid, fd, &self.cfg.app_process, dex);
        }
        #[cfg(not(unix))]
        {
            let _ = (fd, dex);
        }
    }

    fn reap_bridge(&mut self, kill_old: bool) {
        #[cfg(unix)]
        {
            unix::reap_bridge(&mut self.bridge_pid, kill_old);
        }
        #[cfg(not(unix))]
        {
            let _ = kill_old;
        }
    }

    fn read_proc(&self, pid: u32, file: &str) -> Option<String> {
        let path = format!("{}/{}/{}", self.cfg.proc_root, pid, file);
        fs::read_to_string(path).ok()
    }

    fn proc_task_ids(&self, pid: u32) -> Vec<u32> {
        let dir = format!("{}/{}/task", self.cfg.proc_root, pid);
        let mut out = Vec::new();
        if let Ok(entries) = fs::read_dir(dir) {
            for e in entries.flatten() {
                if let Some(s) = e.file_name().to_str() {
                    if let Ok(t) = s.parse::<u32>() {
                        if t > 0 {
                            out.push(t);
                        }
                    }
                }
            }
        }
        out
    }

    fn stat_owner(&self, path: &str) -> Option<u32> {
        #[cfg(unix)]
        {
            unix::stat_owner(path)
        }
        #[cfg(not(unix))]
        {
            let _ = path;
            None
        }
    }

    fn stat_meta(&self, path: &str) -> Option<(u64, u64, i64, i64)> {
        #[cfg(unix)]
        {
            unix::stat_meta(path)
        }
        #[cfg(not(unix))]
        {
            let _ = path;
            None
        }
    }

    fn fd_link(&self, pid: u32, fd: i32) -> Option<String> {
        let link = format!("/proc/{pid}/fd/{fd}");
        fs::read_link(link)
            .ok()
            .map(|p| p.to_string_lossy().into_owned())
    }

    fn fd_info_pos(&self, pid: u32, fd: i32) -> Option<i64> {
        let path = format!("/proc/{pid}/fdinfo/{fd}");
        let text = fs::read_to_string(path).ok()?;
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("pos:") {
                return c_atoi64(rest.trim_start());
            }
        }
        None
    }

    fn open_audio_fd(&self, link: &str) -> Option<i32> {
        #[cfg(unix)]
        {
            unix::open_cloexec(link)
        }
        #[cfg(not(unix))]
        {
            let _ = link;
            None
        }
    }

    fn listen(&self) -> Result<i32, PlatformError> {
        #[cfg(unix)]
        {
            unix::listen_abstract(&self.cfg.socket_name)
        }
        #[cfg(not(unix))]
        {
            Err(PlatformError::Unavailable("abstract sockets are Unix-only"))
        }
    }

    fn accept(&self, listen_fd: i32) -> Option<i32> {
        #[cfg(unix)]
        {
            unix::accept_fd(listen_fd)
        }
        #[cfg(not(unix))]
        {
            let _ = listen_fd;
            None
        }
    }

    fn peer_uid(&self, fd: i32) -> Option<u32> {
        #[cfg(unix)]
        {
            unix::peer_uid(fd)
        }
        #[cfg(not(unix))]
        {
            let _ = fd;
            None
        }
    }

    fn set_timeouts(&self, fd: i32) {
        #[cfg(unix)]
        {
            unix::set_timeouts(fd);
        }
        #[cfg(not(unix))]
        {
            let _ = fd;
        }
    }

    fn recv_request(&self, fd: i32) -> Option<String> {
        #[cfg(unix)]
        {
            unix::recv_request(fd)
        }
        #[cfg(not(unix))]
        {
            let _ = fd;
            None
        }
    }

    fn send_all(&self, fd: i32, data: &[u8]) -> bool {
        #[cfg(unix)]
        {
            unix::send_all(fd, data)
        }
        #[cfg(not(unix))]
        {
            let _ = (fd, data);
            false
        }
    }

    fn send_fd(&self, fd: i32, payload: &[u8], pass_fd: i32) -> bool {
        #[cfg(unix)]
        {
            unix::send_fd(fd, payload, pass_fd)
        }
        #[cfg(not(unix))]
        {
            let _ = (fd, payload, pass_fd);
            false
        }
    }

    fn close(&self, fd: i32) {
        #[cfg(unix)]
        {
            unix::close_fd(fd);
        }
        #[cfg(not(unix))]
        {
            let _ = fd;
        }
    }
}

/// C `atoi` semantics: skip whitespace, optional sign, leading digits, 0 otherwise.
pub fn c_atoi(s: &str) -> i32 {
    c_atoi64(s).unwrap_or(0) as i32
}

pub fn c_atoi64(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() && b[i].is_ascii_whitespace() {
        i += 1;
    }
    let mut neg = false;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        neg = b[i] == b'-';
        i += 1;
    }
    let start = i;
    let mut v: i64 = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        v = v.wrapping_mul(10).wrapping_add((b[i] - b'0') as i64);
        i += 1;
    }
    if i == start {
        return None;
    }
    Some(if neg { v.wrapping_neg() } else { v })
}

/// C `sscanf("%*s %*s %d %d")` on one line: two tokens skipped, then two ints.
pub fn parse_two_ints_after_two_words(line: &str) -> Option<(i32, i32)> {
    let mut it = line.split_ascii_whitespace();
    it.next()?;
    it.next()?;
    let a = c_atoi(it.next()?);
    let b = c_atoi(it.next()?);
    Some((a, b))
}

/// C `sscanf("%x%n")` on a prefix, returning (hex_value, bytes_consumed).
pub fn parse_hex_prefix(s: &str) -> Option<(u32, usize)> {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() && b[i].is_ascii_whitespace() {
        i += 1;
    }
    let start = i;
    let mut v: u32 = 0;
    while i < b.len() {
        let d = match b[i] {
            b'0'..=b'9' => (b[i] - b'0') as u32,
            b'a'..=b'f' => (b[i] - b'a' + 10) as u32,
            b'A'..=b'F' => (b[i] - b'A' + 10) as u32,
            _ => break,
        };
        v = v.wrapping_mul(16).wrapping_add(d);
        i += 1;
    }
    if i == start { None } else { Some((v, i)) }
}

/// C `sscanf("hrircfg %d %d")` prefix parse.
pub fn parse_hrircfg(s: &str) -> Option<(i32, i32)> {
    let rest = s.strip_prefix("hrircfg")?;
    let mut it = rest.split_ascii_whitespace();
    let a = c_atoi(it.next()?);
    let b = c_atoi(it.next()?);
    Some((a, b))
}

/// C `sscanf(q, "files %d%c") == 1` / `sscanf(q, "open %d %d %llu%c") == 3`.
pub fn parse_files(q: &str) -> Option<i32> {
    let rest = q.strip_prefix("files")?;
    let t = rest.trim_start_matches(|c: char| c.is_ascii_whitespace());
    if t.is_empty() {
        return None;
    }
    let b = t.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if i == start {
        return None;
    }
    if t[i..].bytes().any(|c| !c.is_ascii_whitespace()) {
        return None;
    }
    c_atoi64(&t[..i]).map(|v| v as i32)
}

pub fn parse_open(q: &str) -> Option<(i32, i32, u64)> {
    let rest = q.strip_prefix("open")?;
    let mut it = rest.split_ascii_whitespace();
    let pid = c_atoi(it.next()?);
    let fd = c_atoi(it.next()?);
    let ino = c_atoi64(it.next()?)? as u64;
    if it.next().is_some() {
        return None;
    }
    Some((pid, fd, ino))
}

/// Android platform stub (2H-6-2 will add the real FFI).
/// Raw Unix implementation (no external crates; pure std + minimal libc ABI).
#[cfg(unix)]
#[allow(unsafe_code)]
pub mod unix {
    use super::*;
    use std::ffi::CString;
    use std::os::raw::{c_char, c_int, c_void};
    use std::os::unix::ffi::OsStringExt;

    const AF_UNIX: c_int = 1;
    const SOCK_STREAM: c_int = 1;
    const SOCK_CLOEXEC: c_int = 0o2000000;
    const O_CLOEXEC: c_int = 0o2000000;
    const SOL_SOCKET: c_int = 1;
    const SO_RCVTIMEO: c_int = 20;
    const SO_SNDTIMEO: c_int = 21;
    const SO_PEERCRED: c_int = 17;
    const MSG_NOSIGNAL: c_int = 0x4000;
    const O_RDONLY: c_int = 0;
    const O_WRONLY: c_int = 1;
    const O_RDWR: c_int = 2;
    const O_CREAT: c_int = 0o100;
    const O_TRUNC: c_int = 0o1000;
    const O_NONBLOCK: c_int = 0o4000;
    const EINTR: c_int = 4;
    const EAGAIN: c_int = 11;
    const POLLIN: i16 = 1;
    const SIGKILL: c_int = 9;
    const SIGTERM: c_int = 15;
    const SIGPIPE: c_int = 13;
    const WNOHANG: c_int = 1;
    const SCM_RIGHTS: c_int = 1;
    const F_GETFD: c_int = 1;
    const F_SETFD: c_int = 2;
    const FD_CLOEXEC: c_int = 1;
    const MAX_OUT: usize = 2 << 20;

    #[repr(C)]
    struct Timeval {
        tv_sec: i64,
        tv_usec: i64,
    }
    #[repr(C)]
    struct Ucred {
        pid: i32,
        uid: u32,
        gid: u32,
    }
    #[repr(C)]
    struct SockAddrUn {
        sun_family: u16,
        sun_path: [u8; 108],
    }
    #[repr(C)]
    struct PollFd {
        fd: c_int,
        events: i16,
        revents: i16,
    }
    #[repr(C)]
    struct Stat {
        st_dev: u64,
        st_ino: u64,
        st_nlink: u64,
        st_mode: u32,
        st_uid: u32,
        st_gid: u32,
        _pad0: u32,
        st_rdev: u64,
        st_size: i64,
        st_blksize: i64,
        st_blocks: i64,
        st_atim: (i64, i64),
        st_mtim: (i64, i64),
        st_ctim: (i64, i64),
        _unused: [i64; 3],
    }
    #[repr(C)]
    struct Iovec {
        iov_base: *mut c_void,
        iov_len: usize,
    }
    #[repr(C)]
    struct MsgHdr {
        msg_name: *mut c_void,
        msg_namelen: u32,
        msg_iov: *mut Iovec,
        msg_iovlen: usize,
        msg_control: *mut c_void,
        msg_controllen: usize,
        msg_flags: c_int,
    }
    #[repr(C)]
    struct CmsgHdr {
        cmsg_len: usize,
        cmsg_level: c_int,
        cmsg_type: c_int,
    }

    unsafe extern "C" {
        fn socket(domain: c_int, ty: c_int, proto: c_int) -> c_int;
        fn bind(fd: c_int, addr: *const c_void, len: u32) -> c_int;
        fn connect(fd: c_int, addr: *const c_void, len: u32) -> c_int;
        fn listen(fd: c_int, backlog: c_int) -> c_int;
        fn accept4(fd: c_int, addr: *mut c_void, len: *mut u32, flags: c_int) -> c_int;
        fn getsockopt(
            fd: c_int,
            level: c_int,
            opt: c_int,
            val: *mut c_void,
            len: *mut u32,
        ) -> c_int;
        fn setsockopt(fd: c_int, level: c_int, opt: c_int, val: *const c_void, len: u32) -> c_int;
        fn recv(fd: c_int, buf: *mut c_void, len: usize, flags: c_int) -> isize;
        fn send(fd: c_int, buf: *const c_void, len: usize, flags: c_int) -> isize;
        fn write(fd: c_int, buf: *const c_void, len: usize) -> isize;
        fn sendmsg(fd: c_int, msg: *const MsgHdr, flags: c_int) -> isize;
        fn close(fd: c_int) -> c_int;
        fn pipe2(fds: *mut c_int, flags: c_int) -> c_int;
        fn fork() -> c_int;
        fn execve(
            path: *const c_char,
            argv: *const *const c_char,
            envp: *const *const c_char,
        ) -> c_int;
        fn poll(fds: *mut PollFd, nfds: u64, timeout: c_int) -> c_int;
        fn read(fd: c_int, buf: *mut c_void, len: usize) -> isize;
        fn kill(pid: c_int, sig: c_int) -> c_int;
        fn waitpid(pid: c_int, status: *mut c_int, options: c_int) -> c_int;
        fn open(path: *const c_char, flags: c_int, ...) -> c_int;
        fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
        fn stat(path: *const c_char, st: *mut Stat) -> c_int;
        fn fstat(fd: c_int, st: *mut Stat) -> c_int;
        fn signal(sig: c_int, handler: usize) -> usize;
        fn umask(mask: u32) -> u32;
        fn dup2(oldfd: c_int, newfd: c_int) -> c_int;
        fn _exit(code: c_int) -> !;
        fn nanosleep(req: *const (i64, i64), rem: *mut c_void) -> c_int;
    }

    fn cstr(s: &str) -> Option<CString> {
        CString::new(s).ok()
    }

    pub fn init_signals() {
        unsafe {
            signal(SIGPIPE, 1); // SIG_IGN
            umask(0o077);
        }
    }

    pub fn listen_abstract(name: &str) -> Result<i32, PlatformError> {
        let fd = unsafe { socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0) };
        if fd < 0 {
            return Err(PlatformError::Io("socket failed".into()));
        }
        let mut a = SockAddrUn {
            sun_family: AF_UNIX as u16,
            sun_path: [0; 108],
        };
        let bytes = name.as_bytes();
        if bytes.is_empty() || bytes.len() > 107 {
            unsafe {
                close(fd);
            }
            return Err(PlatformError::Io("invalid socket name".into()));
        }
        a.sun_path[1..1 + bytes.len()].copy_from_slice(bytes);
        let len = (std::mem::offset_of!(SockAddrUn, sun_path) + 1 + bytes.len()) as u32;
        let r = unsafe { bind(fd, (&a as *const SockAddrUn).cast(), len) | listen(fd, 4) };
        if r != 0 {
            unsafe {
                close(fd);
            }
            return Err(PlatformError::Io("bind/listen failed".into()));
        }
        Ok(fd)
    }

    pub fn accept_fd(listen_fd: i32) -> Option<i32> {
        loop {
            let fd = unsafe {
                accept4(
                    listen_fd,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    SOCK_CLOEXEC,
                )
            };
            if fd >= 0 {
                return Some(fd);
            }
            let e = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
            if e == EINTR || e == 103 {
                continue;
            } // ECONNABORTED
            return None;
        }
    }

    pub fn peer_uid(fd: i32) -> Option<u32> {
        let mut cred = Ucred {
            pid: 0,
            uid: 0,
            gid: 0,
        };
        let mut len = std::mem::size_of::<Ucred>() as u32;
        let r = unsafe {
            getsockopt(
                fd,
                SOL_SOCKET,
                SO_PEERCRED,
                (&mut cred as *mut Ucred).cast(),
                &mut len,
            )
        };
        if r == 0 && len as usize >= std::mem::size_of::<Ucred>() {
            Some(cred.uid)
        } else {
            None
        }
    }

    pub fn set_timeouts(fd: i32) {
        let t = Timeval {
            tv_sec: 3,
            tv_usec: 0,
        };
        unsafe {
            setsockopt(
                fd,
                SOL_SOCKET,
                SO_RCVTIMEO,
                (&t as *const Timeval).cast(),
                std::mem::size_of::<Timeval>() as u32,
            );
            setsockopt(
                fd,
                SOL_SOCKET,
                SO_SNDTIMEO,
                (&t as *const Timeval).cast(),
                std::mem::size_of::<Timeval>() as u32,
            );
        }
    }

    /// Connect to an abstract AF_UNIX socket named `\0<name>` with an explicit
    /// send/receive timeout. Used by the `ai_client` test helper.
    pub fn connect_abstract(name: &str, timeout_ms: u32) -> Result<i32, PlatformError> {
        let bytes = name.as_bytes();
        if bytes.is_empty() || bytes.len() > 107 {
            return Err(PlatformError::Io("invalid socket name".into()));
        }
        let fd = unsafe { socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0) };
        if fd < 0 {
            return Err(PlatformError::Io("socket failed".into()));
        }
        let t = Timeval {
            tv_sec: (timeout_ms / 1000) as i64,
            tv_usec: ((timeout_ms % 1000) * 1000) as i64,
        };
        unsafe {
            setsockopt(
                fd,
                SOL_SOCKET,
                SO_RCVTIMEO,
                (&t as *const Timeval).cast(),
                std::mem::size_of::<Timeval>() as u32,
            );
            setsockopt(
                fd,
                SOL_SOCKET,
                SO_SNDTIMEO,
                (&t as *const Timeval).cast(),
                std::mem::size_of::<Timeval>() as u32,
            );
        }
        let mut a = SockAddrUn {
            sun_family: AF_UNIX as u16,
            sun_path: [0; 108],
        };
        a.sun_path[1..1 + bytes.len()].copy_from_slice(bytes);
        let len = (std::mem::offset_of!(SockAddrUn, sun_path) + 1 + bytes.len()) as u32;
        let r = unsafe { connect(fd, (&a as *const SockAddrUn).cast(), len) };
        if r != 0 {
            let e = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
            unsafe { close(fd) };
            return Err(PlatformError::Io(format!("connect failed (errno={e})")));
        }
        Ok(fd)
    }

    /// Read raw response bytes until the peer closes the connection.
    /// Distinguishes an I/O timeout (EAGAIN/EWOULDBLOCK) from a clean EOF.
    pub fn recv_all(fd: i32) -> Result<Vec<u8>, PlatformError> {
        let mut out = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            let k = unsafe { recv(fd, buf.as_mut_ptr().cast(), buf.len(), 0) };
            if k > 0 {
                if out.len() + k as usize > MAX_OUT {
                    return Err(PlatformError::Io("response too large".into()));
                }
                out.extend_from_slice(&buf[..k as usize]);
                continue;
            }
            if k == 0 {
                return Ok(out);
            }
            let e = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
            if e == EINTR {
                continue;
            }
            if e == EAGAIN || e == 11 {
                return Err(PlatformError::Io("timeout".into()));
            }
            return Err(PlatformError::Io(format!("recv failed (errno={e})")));
        }
    }

    pub fn recv_request(fd: i32) -> Option<String> {
        let mut buf = [0u8; 80];
        let mut n = 0usize;
        while n < 79 {
            let k = unsafe { recv(fd, buf.as_mut_ptr().add(n).cast(), 79 - n, 0) };
            if k <= 0 {
                return None;
            }
            n += k as usize;
            if buf[..n].contains(&b'\n') {
                break;
            }
        }
        let nl = buf[..n].iter().position(|&b| b == b'\n')?;
        Some(String::from_utf8_lossy(&buf[..nl]).into_owned())
    }

    pub fn send_all(fd: i32, data: &[u8]) -> bool {
        let mut off = 0;
        while off < data.len() {
            let k = unsafe { write(fd, data.as_ptr().add(off).cast(), data.len() - off) };
            if k < 0 {
                if std::io::Error::last_os_error().raw_os_error() == Some(EINTR) {
                    continue;
                }
                return false;
            }
            if k == 0 {
                return false;
            }
            off += k as usize;
        }
        true
    }

    pub fn send_fd(fd: i32, payload: &[u8], pass_fd: i32) -> bool {
        let mut iov = Iovec {
            iov_base: payload.as_ptr() as *mut c_void,
            iov_len: payload.len(),
        };
        let mut ctrl = [0u8; 32];
        let hdr = CmsgHdr {
            cmsg_len: ((std::mem::size_of::<CmsgHdr>() + 7) & !7) + std::mem::size_of::<c_int>(),
            cmsg_level: SOL_SOCKET,
            cmsg_type: SCM_RIGHTS,
        };
        unsafe {
            let p = ctrl.as_mut_ptr().cast::<CmsgHdr>();
            p.write(hdr);
            std::ptr::copy_nonoverlapping(
                (&pass_fd as *const c_int).cast::<u8>(),
                ctrl.as_mut_ptr().add(std::mem::size_of::<CmsgHdr>()),
                std::mem::size_of::<c_int>(),
            );
        }
        let ctrl_len = (std::mem::size_of::<CmsgHdr>() + std::mem::size_of::<c_int>() + 7) & !7;
        let msg = MsgHdr {
            msg_name: std::ptr::null_mut(),
            msg_namelen: 0,
            msg_iov: &mut iov,
            msg_iovlen: 1,
            msg_control: ctrl.as_mut_ptr().cast(),
            msg_controllen: ctrl_len,
            msg_flags: 0,
        };
        unsafe { sendmsg(fd, &msg, MSG_NOSIGNAL) >= 0 }
    }

    pub fn close_fd(fd: i32) {
        if fd >= 0 {
            unsafe {
                close(fd);
            }
        }
    }

    pub fn open_cloexec(path: &str) -> Option<i32> {
        let p = cstr(path)?;
        let fd = unsafe { open(p.as_ptr(), O_RDONLY | O_CLOEXEC | O_NONBLOCK) };
        if fd < 0 { None } else { Some(fd) }
    }

    pub fn stat_owner(path: &str) -> Option<u32> {
        let p = cstr(path)?;
        let mut st = std::mem::MaybeUninit::<Stat>::uninit();
        if unsafe { stat(p.as_ptr(), st.as_mut_ptr()) } == 0 {
            Some(unsafe { st.assume_init().st_uid })
        } else {
            None
        }
    }

    pub fn stat_meta(path: &str) -> Option<(u64, u64, i64, i64)> {
        let p = cstr(path)?;
        let mut st = std::mem::MaybeUninit::<Stat>::uninit();
        if unsafe { stat(p.as_ptr(), st.as_mut_ptr()) } == 0 {
            let s = unsafe { st.assume_init() };
            Some((s.st_ino, s.st_size as u64, s.st_mtim.0, s.st_mtim.1))
        } else {
            None
        }
    }

    pub fn open_conf_tmp(path: &str) -> Option<i32> {
        let p = cstr(&format!("{path}.tmp"))?;
        let fd = unsafe { open(p.as_ptr(), O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0o644) };
        if fd < 0 { None } else { Some(fd) }
    }

    pub fn write_all(fd: i32, data: &[u8]) -> bool {
        let mut off = 0;
        while off < data.len() {
            let k = unsafe { write(fd, data.as_ptr().add(off).cast(), data.len() - off) };
            if k <= 0 {
                return false;
            }
            off += k as usize;
        }
        true
    }

    pub fn fsync_fd(fd: i32) -> bool {
        unsafe extern "C" {
            fn fsync(fd: c_int) -> c_int;
        }
        unsafe { fsync(fd) == 0 }
    }

    pub fn chmod_0644(path: &str) {
        unsafe extern "C" {
            fn chmod(path: *const c_char, mode: u32) -> c_int;
        }
        if let Some(p) = cstr(path) {
            unsafe {
                chmod(p.as_ptr(), 0o644);
            }
        }
    }

    pub fn rename_file(from: &str, to: &str) -> bool {
        unsafe extern "C" {
            fn rename(old: *const c_char, new: *const c_char) -> c_int;
        }
        match (cstr(from), cstr(to)) {
            (Some(a), Some(b)) => unsafe { rename(a.as_ptr(), b.as_ptr()) == 0 },
            _ => false,
        }
    }

    pub fn unlink_file(path: &str) {
        unsafe extern "C" {
            fn unlink(path: *const c_char) -> c_int;
        }
        if let Some(p) = cstr(path) {
            unsafe {
                unlink(p.as_ptr());
            }
        }
    }

    pub fn run_cmd(argv: &[&str], limit_ms: u64, classpath: Option<&str>) -> Option<Vec<u8>> {
        #[cfg(unix)]
        {
            if argv.is_empty() {
                return None;
            }
            let cargs: Vec<CString> = argv
                .iter()
                .filter_map(|s| CString::new(s.as_bytes()).ok())
                .collect();
            if cargs.len() != argv.len() {
                return None;
            }
            let mut ptrs: Vec<*const c_char> = cargs.iter().map(|s| s.as_ptr()).collect();
            ptrs.push(std::ptr::null());
            let mut env_c: Vec<CString> = std::env::vars_os()
                .filter_map(|(k, v)| {
                    if k.to_string_lossy() == "CLASSPATH" {
                        return None;
                    }
                    let mut b = k.into_vec();
                    b.push(b'=');
                    b.extend_from_slice(&v.into_vec());
                    CString::new(b).ok()
                })
                .collect();
            if let Some(cp) = classpath {
                if let Some(c) = cstr(&format!("CLASSPATH={cp}")) {
                    env_c.push(c);
                }
            }
            let mut envp: Vec<*const c_char> = env_c.iter().map(|s| s.as_ptr()).collect();
            envp.push(std::ptr::null());
            let mut p = [0 as c_int; 2];
            if unsafe { pipe2(p.as_mut_ptr(), O_CLOEXEC) } != 0 {
                return None;
            }
            let pid = unsafe { fork() };
            if pid < 0 {
                unsafe {
                    close(p[0]);
                    close(p[1]);
                }
                return None;
            }
            if pid == 0 {
                let devnull_c = CString::new("/dev/null").unwrap();
                let devnull = unsafe { open(devnull_c.as_ptr(), O_RDWR) };
                if devnull >= 0 {
                    unsafe {
                        dup2(devnull, 0);
                        dup2(devnull, 2);
                    }
                }
                unsafe {
                    dup2(p[1], 1);
                }
                unsafe {
                    execve(ptrs[0], ptrs.as_ptr(), envp.as_ptr());
                    let e = std::io::Error::last_os_error().raw_os_error();
                    let pp = std::ffi::CStr::from_ptr(ptrs[0])
                        .to_string_lossy()
                        .into_owned();
                    let meta = std::fs::metadata(&pp);
                    let dir = std::path::Path::new(&pp)
                        .parent()
                        .and_then(|d| std::fs::read_dir(d).ok())
                        .map(|it| {
                            it.filter_map(|e| {
                                e.ok().map(|e| e.file_name().to_string_lossy().into_owned())
                            })
                            .collect::<Vec<_>>()
                        });
                    let _ = std::fs::write(
                        "/tmp/audioinfo_exec_err",
                        format!(
                            "meta={:?} dir={:?} {:?} {:?} args={:?}\n",
                            meta,
                            dir,
                            std::ffi::CStr::from_ptr(ptrs[0]),
                            e,
                            ptrs.iter()
                                .map(|p| if p.is_null() {
                                    "NULL".to_string()
                                } else {
                                    std::ffi::CStr::from_ptr(*p).to_string_lossy().into_owned()
                                })
                                .collect::<Vec<_>>()
                        ),
                    );
                    _exit(127);
                }
            }
            unsafe {
                close(p[1]);
            }
            let deadline = Instant::now() + Duration::from_millis(limit_ms);
            let mut out: Vec<u8> = Vec::new();
            loop {
                let left = deadline
                    .saturating_duration_since(Instant::now())
                    .as_millis() as c_int;
                if left <= 0 || out.len() >= MAX_OUT {
                    break;
                }
                let mut f = PollFd {
                    fd: p[0],
                    events: POLLIN,
                    revents: 0,
                };
                let r = unsafe { poll(&mut f, 1, left) };
                if r < 0 && std::io::Error::last_os_error().raw_os_error() == Some(EINTR) {
                    continue;
                }
                if r <= 0 {
                    break;
                }
                let want = (MAX_OUT - out.len()).min(256 * 1024);
                let mut tmp = vec![0u8; want];
                let n = unsafe { read(p[0], tmp.as_mut_ptr().cast(), want) };
                if n < 0 && std::io::Error::last_os_error().raw_os_error() == Some(EINTR) {
                    continue;
                }
                if n <= 0 {
                    break;
                }
                tmp.truncate(n as usize);
                out.extend_from_slice(&tmp);
            }
            unsafe {
                close(p[0]);
                kill(pid, SIGKILL);
                while waitpid(pid, std::ptr::null_mut(), 0) < 0
                    && std::io::Error::last_os_error().raw_os_error() == Some(EINTR)
                {
                }
            }
            for b in &mut out {
                if *b == 0 {
                    *b = b' ';
                }
            }
            Some(out)
        }
        #[cfg(not(unix))]
        {
            let _ = (argv, limit_ms);
            None
        }
    }

    pub fn reap_bridge(bridge_pid: &mut Cell<i32>, kill_old: bool) {
        let pid = bridge_pid.get();
        if pid <= 0 {
            return;
        }
        unsafe {
            let r = waitpid(pid, std::ptr::null_mut(), WNOHANG);
            if r > 0 {
                bridge_pid.set(0);
                return;
            }
            if !kill_old {
                return;
            }
            kill(pid, SIGTERM);
            for _ in 0..20 {
                if waitpid(pid, std::ptr::null_mut(), WNOHANG) > 0 {
                    bridge_pid.set(0);
                    return;
                }
                let ts = (0i64, 20_000_000i64);
                nanosleep(&ts, std::ptr::null_mut());
            }
            kill(pid, SIGKILL);
            waitpid(pid, std::ptr::null_mut(), 0);
            bridge_pid.set(0);
        }
    }

    pub fn spawn_bridge(bridge_pid: &mut Cell<i32>, fd: i32, app_process: &str, dex: &str) {
        reap_bridge(bridge_pid, true);
        let c_app = match cstr(app_process) {
            Some(x) => x,
            None => return,
        };
        let c_bin = cstr("/system/bin").unwrap();
        let c_class = cstr("org.lunaris.dolby.info.SpatialBridge").unwrap();
        let args = [
            c_app.as_ptr(),
            c_bin.as_ptr(),
            c_class.as_ptr(),
            std::ptr::null(),
        ];
        let mut env_c: Vec<CString> = std::env::vars_os()
            .filter_map(|(k, v)| {
                if k.to_string_lossy() == "CLASSPATH" {
                    return None;
                }
                let mut b = k.into_vec();
                b.push(b'=');
                b.extend_from_slice(&v.into_vec());
                CString::new(b).ok()
            })
            .collect();
        if let Some(c) = cstr(&format!("CLASSPATH={dex}")) {
            env_c.push(c);
        }
        let mut env: Vec<*const c_char> = env_c.iter().map(|s| s.as_ptr()).collect();
        env.push(std::ptr::null());
        let pid = unsafe { fork() };
        if pid < 0 {
            return;
        }
        if pid == 0 {
            let z = Timeval {
                tv_sec: 0,
                tv_usec: 0,
            };
            unsafe {
                setsockopt(
                    fd,
                    SOL_SOCKET,
                    SO_RCVTIMEO,
                    (&z as *const Timeval).cast(),
                    std::mem::size_of::<Timeval>() as u32,
                );
                setsockopt(
                    fd,
                    SOL_SOCKET,
                    SO_SNDTIMEO,
                    (&z as *const Timeval).cast(),
                    std::mem::size_of::<Timeval>() as u32,
                );
                let c_null = cstr("/dev/null").unwrap();
                let devnull = open(c_null.as_ptr(), O_RDWR);
                dup2(fd, 0);
                dup2(fd, 1);
                if devnull >= 0 {
                    dup2(devnull, 2);
                }
                execve(c_app.as_ptr(), args.as_ptr(), env.as_ptr());
                _exit(127);
            }
        }
        bridge_pid.set(pid);
    }
}

/// Android implementation: delegates every Linux syscall / path / subprocess
/// operation to `HostPlatform` (which uses `unix::*` on Android), adding
/// bionic `__system_property_get` for native properties.
pub struct AndroidPlatform {
    inner: HostPlatform,
}

impl AndroidPlatform {
    pub fn new(cfg: Config) -> Self {
        Self {
            inner: HostPlatform::new(cfg),
        }
    }
}

impl Platform for AndroidPlatform {
    fn property_get(&self, name: &str) -> Option<String> {
        if let Some(v) = self.inner.prop_file_get(name) {
            return Some(v);
        }
        #[cfg(target_os = "android")]
        {
            android_prop::get(name)
        }
        #[cfg(not(target_os = "android"))]
        {
            None
        }
    }

    fn service_pid(&self, svc: &str) -> i32 {
        // Must go through AndroidPlatform::property_get (bionic __system_property_get),
        // not inner.service_pid -> HostPlatform::property_get (PROP_FILE only).
        // C service_pid() (app/helper/audioinfo.c:156-166) calls atoi(v) on the
        // __system_property_get result: empty or non-numeric -> 0; c_atoi matches
        // C atoi semantics exactly (leading whitespace/sign/digits, 0 otherwise).
        let key = format!("init.svc_debug_pid.{svc}");
        c_atoi(&self.property_get(&key).unwrap_or_default())
    }
    fn dumpsys(&self, name: &str) -> Option<Vec<u8>> {
        self.inner.dumpsys(name)
    }
    fn logcat(&self, args: &[&str]) -> Option<Vec<u8>> {
        self.inner.logcat(args)
    }
    fn setprop(&self, name: &str, value: &str) {
        self.inner.setprop(name, value);
    }
    fn run_sh(&self, args: &[&str], limit_ms: u64) -> Option<Vec<u8>> {
        self.inner.run_sh(args, limit_ms)
    }
    fn run_app_process(
        &self,
        class: &str,
        args: &[&str],
        dex: &str,
        limit_ms: u64,
    ) -> Option<Vec<u8>> {
        self.inner.run_app_process(class, args, dex, limit_ms)
    }
    fn spawn_bridge(&mut self, fd: i32, dex: &str) {
        self.inner.spawn_bridge(fd, dex);
    }
    fn reap_bridge(&mut self, kill_old: bool) {
        self.inner.reap_bridge(kill_old);
    }
    fn read_proc(&self, pid: u32, file: &str) -> Option<String> {
        self.inner.read_proc(pid, file)
    }
    fn proc_task_ids(&self, pid: u32) -> Vec<u32> {
        self.inner.proc_task_ids(pid)
    }
    fn stat_owner(&self, path: &str) -> Option<u32> {
        self.inner.stat_owner(path)
    }
    fn stat_meta(&self, path: &str) -> Option<(u64, u64, i64, i64)> {
        self.inner.stat_meta(path)
    }
    fn fd_link(&self, pid: u32, fd: i32) -> Option<String> {
        self.inner.fd_link(pid, fd)
    }
    fn fd_info_pos(&self, pid: u32, fd: i32) -> Option<i64> {
        self.inner.fd_info_pos(pid, fd)
    }
    fn open_audio_fd(&self, link: &str) -> Option<i32> {
        self.inner.open_audio_fd(link)
    }
    fn listen(&self) -> Result<i32, PlatformError> {
        self.inner.listen()
    }
    fn accept(&self, listen_fd: i32) -> Option<i32> {
        self.inner.accept(listen_fd)
    }
    fn peer_uid(&self, fd: i32) -> Option<u32> {
        self.inner.peer_uid(fd)
    }
    fn set_timeouts(&self, fd: i32) {
        self.inner.set_timeouts(fd);
    }
    fn recv_request(&self, fd: i32) -> Option<String> {
        self.inner.recv_request(fd)
    }
    fn send_all(&self, fd: i32, data: &[u8]) -> bool {
        self.inner.send_all(fd, data)
    }
    fn send_fd(&self, fd: i32, payload: &[u8], pass_fd: i32) -> bool {
        self.inner.send_fd(fd, payload, pass_fd)
    }
    fn close(&self, fd: i32) {
        self.inner.close(fd);
    }
}

/// Bionic system properties. Kept in a separate cfg-gated module so the
/// crate root `#![deny(unsafe_code)]` stays intact and no `libc` crate is
/// added: Rust std already links bionic `libc.so` on Android.
#[cfg(target_os = "android")]
#[allow(unsafe_code)]
mod android_prop {
    use std::ffi::{CStr, CString};
    use std::os::raw::{c_char, c_int};

    const PROP_VALUE_MAX: usize = 92;

    unsafe extern "C" {
        fn __system_property_get(name: *const c_char, value: *mut c_char) -> c_int;
    }

    pub fn get(name: &str) -> Option<String> {
        let cname = CString::new(name).ok()?;
        let mut buf = [0u8; PROP_VALUE_MAX];
        let n = unsafe { __system_property_get(cname.as_ptr(), buf.as_mut_ptr().cast::<c_char>()) };
        if n <= 0 {
            return None;
        }
        let s = unsafe { CStr::from_ptr(buf.as_ptr().cast::<c_char>()) };
        Some(s.to_string_lossy().into_owned())
    }
}
