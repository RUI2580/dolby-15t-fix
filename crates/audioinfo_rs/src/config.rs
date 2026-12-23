//! Atomic single-key update of `config.conf` (tmp + fsync + rename).

#[cfg(unix)]
use crate::platform::unix;

pub fn save_conf(path: &str, key: &str, val: &str) {
    let Ok(input) = std::fs::read_to_string(path) else {
        return;
    };
    let tmp = format!("{path}.tmp");
    #[cfg(unix)]
    let Some(fd) = unix::open_conf_tmp(path) else {
        return;
    };
    let mut out = String::new();
    let mut replaced = false;
    for line in input.split_inclusive('\n') {
        let body = line.trim_end_matches(['\r', '\n']);
        if !replaced && body.starts_with(key) && body.as_bytes().get(key.len()) == Some(&b'=') {
            out.push_str(key);
            out.push('=');
            out.push_str(val);
            out.push('\n');
            replaced = true;
        } else {
            out.push_str(line);
            if !line.ends_with('\n') {
                out.push('\n');
            }
        }
    }
    if !replaced {
        out.push_str(key);
        out.push('=');
        out.push_str(val);
        out.push('\n');
    }
    #[cfg(unix)]
    {
        let ok = unix::write_all(fd, out.as_bytes()) && unix::fsync_fd(fd);
        unix::close_fd(fd);
        if ok {
            unix::chmod_0644(&tmp);
            if !unix::rename_file(&tmp, path) {
                unix::unlink_file(&tmp);
            }
        } else {
            unix::unlink_file(&tmp);
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tmp;
        let _ = std::fs::write(path, out);
    }
}
