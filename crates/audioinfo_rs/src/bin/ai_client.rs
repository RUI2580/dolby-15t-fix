//! Minimal raw-byte client for the audioinfo abstract Unix socket.
//! Used for real-device A/B verification; does not inspect peer UID.

#![deny(unsafe_code)]

const DEFAULT_SOCKET: &str = "dolby_pjz110_audioinfo";
const DEFAULT_TIMEOUT_MS: u32 = 3000;

#[cfg(unix)]
fn main() {
    use audioinfo_rs::platform::unix::{close_fd, connect_abstract, recv_all, send_all};
    use std::io::Write;

    let mut socket = DEFAULT_SOCKET.to_string();
    let mut timeout_ms = DEFAULT_TIMEOUT_MS;
    let mut request: Option<String> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("usage: ai_client [--socket <name>] [--timeout-ms <ms>] <request>");
                println!("请求自动补 \\n（audioinfo 服务端要求换行结尾）");
                return;
            }
            "--socket" => match args.next() {
                Some(v) => socket = v,
                None => {
                    eprintln!("ai_client: --socket requires a value");
                    std::process::exit(2);
                }
            },
            "--timeout-ms" => match args.next() {
                Some(v) => match v.parse::<u32>() {
                    Ok(ms) => timeout_ms = ms,
                    Err(_) => {
                        eprintln!("ai_client: invalid --timeout-ms: {v}");
                        std::process::exit(2);
                    }
                },
                None => {
                    eprintln!("ai_client: --timeout-ms requires a value");
                    std::process::exit(2);
                }
            },
            _ if arg.starts_with('-') => {
                eprintln!("ai_client: unknown option: {arg}");
                std::process::exit(2);
            }
            _ => {
                request = Some(arg);
            }
        }
    }
    let request = match request {
        Some(r) if !r.is_empty() => r,
        _ => {
            eprintln!("usage: ai_client [--socket <name>] [--timeout-ms <ms>] <request>");
            std::process::exit(2);
        }
    };

    let fd = match connect_abstract(&socket, timeout_ms) {
        Ok(fd) => fd,
        Err(e) => {
            eprintln!("ai_client: {e:?}");
            std::process::exit(2);
        }
    };
    let mut payload = request.into_bytes();
    if payload.last() != Some(&b'\n') {
        payload.push(b'\n');
    }
    if !send_all(fd, &payload) {
        close_fd(fd);
        eprintln!("ai_client: send failed");
        std::process::exit(3);
    }
    match recv_all(fd) {
        Ok(bytes) => {
            close_fd(fd);
            if std::io::stdout().write_all(&bytes).is_err() {
                std::process::exit(3);
            }
        }
        Err(e) => {
            close_fd(fd);
            let msg = format!("{e:?}");
            if msg.contains("timeout") {
                eprintln!("ai_client: {msg}");
                std::process::exit(4);
            }
            eprintln!("ai_client: {msg}");
            std::process::exit(3);
        }
    }
}

#[cfg(not(unix))]
fn main() {
    eprintln!("ai_client: requires a Unix abstract socket");
    std::process::exit(2);
}
