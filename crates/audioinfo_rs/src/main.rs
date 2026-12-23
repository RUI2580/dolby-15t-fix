//! audioinfo helper entry point (pure logic + host mock platform).

use audioinfo_rs::parsers::Ac4State;
use audioinfo_rs::platform::{Config, HostPlatform};

fn main() {
    #[cfg(unix)]
    audioinfo_rs::platform::unix::init_signals();
    let cfg = Config::from_env();
    let dex = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "/dev/null".to_string());
    let mut plat = HostPlatform::new(cfg.clone());
    let mut state = Ac4State::default();
    let code = audioinfo_rs::run_server(&mut plat, &mut state, &cfg, &dex);
    std::process::exit(code);
}
