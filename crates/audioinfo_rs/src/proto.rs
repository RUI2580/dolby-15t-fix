//! Request/response protocol: one text line in, raw byte stream out until EOF.

use crate::commands::dispatch;
use crate::parsers::Ac4State;
use crate::platform::{Config, Platform};

pub fn serve_connection(
    plat: &mut dyn Platform,
    state: &mut Ac4State,
    cfg: &Config,
    dex: &str,
    fd: i32,
) {
    let Some(owner) = plat.stat_owner(&cfg.app_data) else {
        return;
    };
    if plat.peer_uid(fd) != Some(owner) {
        return;
    }
    plat.set_timeouts(fd);
    let Some(q) = plat.recv_request(fd) else {
        return;
    };
    if let Some(out) = dispatch(plat, state, cfg, dex, fd, &q, owner) {
        plat.send_all(fd, &out);
    }
}
