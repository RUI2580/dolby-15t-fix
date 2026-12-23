//! audioinfo helper entry point (pure logic + platform backend).

use audioinfo_rs::parsers::Ac4State;
#[cfg(target_os = "android")]
use audioinfo_rs::platform::AndroidPlatform;
use audioinfo_rs::platform::Config;
#[cfg(not(target_os = "android"))]
use audioinfo_rs::platform::HostPlatform;

fn main() {
    #[cfg(unix)]
    audioinfo_rs::platform::unix::init_signals();
    let cfg = Config::from_env();
    let dex = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "/dev/null".to_string());
    #[cfg(target_os = "android")]
    let mut plat = AndroidPlatform::new(cfg.clone());
    #[cfg(not(target_os = "android"))]
    let mut plat = HostPlatform::new(cfg.clone());
    let mut state = Ac4State::default();
    let code = audioinfo_rs::run_server(&mut plat, &mut state, &cfg, &dex);
    std::process::exit(code);
}
