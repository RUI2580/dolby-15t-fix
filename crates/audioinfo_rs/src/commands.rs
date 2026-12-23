//! 20-command whitelist dispatch ported from `audioinfo.c:serve()`.

use crate::config::save_conf;
use crate::parsers::{
    Ac4State, ac4cfg, audio_name, bluetooth, codecs, extractor, headpose, hrircfg, player, spatial,
};
use crate::platform::{Config, Platform, c_atoi, parse_files, parse_open};

/// Returns `None` when the command must produce no response at all.
pub fn dispatch(
    plat: &mut dyn Platform,
    state: &mut Ac4State,
    cfg: &Config,
    dex: &str,
    conn_fd: i32,
    q: &str,
    uid: u32,
) -> Option<Vec<u8>> {
    match q {
        "flinger" => plat.dumpsys("media.audio_flinger"),
        "codecs" => plat.dumpsys("media.resource_manager").map(|b| codecs(&b)),
        "extractor" => {
            let media = plat.service_pid("media");
            Some(extractor(
                &plat.dumpsys("media.extractor").unwrap_or_default(),
                media,
            ))
        }
        "bluetooth" => Some(bluetooth(
            &plat.dumpsys("bluetooth_manager").unwrap_or_default(),
        )),
        "player" => Some(player(&plat.dumpsys("media.player").unwrap_or_default())),
        "ac4" => Some(state.ac4(plat, cfg)),
        "ac4cfg" => Some(ac4cfg(plat)),
        "set_ac4ims 0" | "set_ac4ims 1" => {
            let v = &q[11..];
            plat.setprop("debug.mio.dolby.ac4ims", v);
            save_conf(&cfg.module_conf, "AC4_IMS", v);
            Some(b"ok\n".to_vec())
        }
        "hrircfg" => Some(hrircfg(plat, cfg)),
        "spatial" => plat.dumpsys("media.audio_policy").map(|b| spatial(&b)),
        "headpose" => plat.dumpsys("sensorservice").map(|b| headpose(&b)),
        "spatial_bridge" => {
            plat.spawn_bridge(conn_fd, dex);
            None
        }
        "quiet" => {
            let class = "org.lunaris.dolby.info.QuietChannel";
            let uid_s = uid.to_string();
            plat.run_app_process(class, &[&uid_s], dex, 8000)
        }
        _ => {
            if q.len() == 13 && q.starts_with("set_ac4tune ") {
                let b = q.as_bytes()[12];
                if (b'0'..=b'3').contains(&b) {
                    let v = &q[12..13];
                    plat.setprop("debug.mio.dolby.ac4tune", v);
                    save_conf(&cfg.module_conf, "AC4_TUNE", v);
                    return Some(b"ok\n".to_vec());
                }
            }
            if q.len() == 10 && q.starts_with("set_hrir ") {
                let b = q.as_bytes()[9];
                if (b'0'..=b'3').contains(&b) {
                    let v = &q[9..10];
                    let out = plat.run_sh(&[v], 5000);
                    let want = format!("HRIR {v} ok");
                    let ok = out
                        .as_deref()
                        .map(|b| String::from_utf8_lossy(b).contains(&want))
                        .unwrap_or(false);
                    if ok {
                        save_conf(&cfg.module_conf, "HRIR", v);
                    }
                    return Some(if ok {
                        b"ok\n".to_vec()
                    } else {
                        b"fail\n".to_vec()
                    });
                }
            }
            if let Some(pid) = parse_files(q) {
                let mut out = Vec::new();
                list_files(plat, cfg, pid, &mut out);
                list_files(plat, cfg, plat.service_pid("media"), &mut out);
                list_files(plat, cfg, plat.service_pid("mediaextractor"), &mut out);
                return Some(out);
            }
            if let Some((pid, fd, ino)) = parse_open(q) {
                return Some(give_file(plat, cfg, conn_fd, pid, fd, ino));
            }
            None
        }
    }
}

fn list_files(plat: &dyn Platform, cfg: &Config, pid: i32, out: &mut Vec<u8>) {
    if pid <= 1 {
        return;
    }
    let dir = format!("/proc/{pid}/fd");
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut count = 0;
    for e in entries.flatten() {
        if count >= 32 {
            break;
        }
        let Some(name) = e.file_name().to_str().map(|s| s.to_string()) else {
            continue;
        };
        if !name.as_bytes().first().is_some_and(u8::is_ascii_digit) {
            continue;
        }
        let fd = c_atoi(&name);
        let Some(link) = plat.fd_link(pid as u32, fd) else {
            continue;
        };
        if !audio_name(&link, &cfg.music) {
            continue;
        }
        let link_name = format!("/proc/{pid}/fd/{fd}");
        let Some(meta) = plat.stat_meta(&link_name) else {
            continue;
        };
        if !std::fs::metadata(&link_name)
            .map(|m| m.is_file())
            .unwrap_or(false)
        {
            continue;
        }
        let pos = plat.fd_info_pos(pid as u32, fd).unwrap_or(0);
        out.extend_from_slice(format!("{} {} {} {} {}\n", pid, fd, meta.0, meta.1, pos).as_bytes());
        count += 1;
    }
}

fn give_file(
    plat: &dyn Platform,
    cfg: &Config,
    conn_fd: i32,
    pid: i32,
    fd: i32,
    ino: u64,
) -> Vec<u8> {
    if pid <= 1 || fd < 0 {
        return b"gone\n".to_vec();
    }
    let Some(link) = plat.fd_link(pid as u32, fd) else {
        return b"gone\n".to_vec();
    };
    if !audio_name(&link, &cfg.music) {
        return b"gone\n".to_vec();
    }
    let link_name = format!("/proc/{pid}/fd/{fd}");
    let Some(meta) = plat.stat_meta(&link_name) else {
        return b"gone\n".to_vec();
    };
    if !std::fs::metadata(&link_name)
        .map(|m| m.is_file())
        .unwrap_or(false)
        || meta.0 != ino
    {
        return b"gone\n".to_vec();
    }
    let Some(f) = plat.open_audio_fd(&link_name) else {
        return b"denied\n".to_vec();
    };
    let fstat = plat.stat_meta(&format!("/proc/self/fd/{f}"));
    let ok = fstat.map(|n| n.0 == meta.0).unwrap_or(false)
        && std::fs::metadata(format!("/proc/self/fd/{f}"))
            .map(|m| m.is_file())
            .unwrap_or(false);
    let res = if ok {
        plat.send_fd(conn_fd, b"ok\n", f);
        Vec::new()
    } else {
        b"denied\n".to_vec()
    };
    plat.close(f);
    res
}
