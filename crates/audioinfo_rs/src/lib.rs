//! Pure-logic port of `app/helper/audioinfo.c` (835 lines).
//!
//! Stage 2H-6-1 migrates parsing, dispatch, protocol and config handling behind
//! the `Platform` trait. Android FFI and live-device A/B are deferred to 2H-6-2+.
#![deny(unsafe_code)]

pub mod commands;
pub mod config;
pub mod parsers;
pub mod platform;
pub mod proto;

use parsers::Ac4State;
use platform::{Config, Platform};

pub fn run_server(plat: &mut dyn Platform, state: &mut Ac4State, cfg: &Config, dex: &str) -> i32 {
    let Ok(listen_fd) = plat.listen() else {
        return 1;
    };
    loop {
        plat.reap_bridge(false);
        let Some(fd) = plat.accept(listen_fd) else {
            return 1;
        };
        proto::serve_connection(plat, state, cfg, dex, fd);
        plat.close(fd);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codecs_outputs_tags_only() {
        let out = parsers::codecs(b"AudioFlinger\n AAC\n E-AC-3\n");
        assert_eq!(
            String::from_utf8_lossy(&out),
            "AudioFlinger\n AAC\n E-AC-3\n"
        );
    }

    #[test]
    fn extractor_strips_source_and_keeps_pid() {
        let b = b"Available\nRecent extractors, most recent first:\n  12-03: MPEG4Extractor for mime NULL, source X(fd(/mnt/My Song, pid 9.m4a)), pid 3588: active\n    track {mime: (char*) audio/eac3} : active\n";
        let out = parsers::extractor(b, 0);
        let s = String::from_utf8_lossy(&out);
        assert!(!s.contains("My Song"));
        assert!(s.contains("3588"));
    }

    #[test]
    fn bluetooth_keeps_codec_line_and_replaces_nul() {
        let out = parsers::bluetooth(b"private 11:22\n a\0b\n  x mCodecConfig: {codecName:LDAC}\n");
        assert_eq!(
            String::from_utf8_lossy(&out),
            "mCodecConfig: {codecName:LDAC}\n"
        );
    }

    #[test]
    fn player_keeps_attribution_pid_only() {
        let b = b" Client\n  AttributionSource(AttributionSourceState{pid: 25329, uid: 10678}), connId(2)\n  url(https://secret.example/song.m4a)\n";
        let out = parsers::player(b);
        assert_eq!(String::from_utf8_lossy(&out), "25329\n");
    }

    #[test]
    fn spatial_keeps_header_and_recenter() {
        let b = b"Other\n Spatializer:\n  mLevel: MULTICHANNEL\n  Desired: WORLD_RELATIVE\n  CommandLog:\n  secret\n  SpatializerPoseController:\n    autoRecenterWindowDuration: 6000.0000 ms\n";
        let out = parsers::spatial(b);
        let s = String::from_utf8_lossy(&out);
        assert!(s.contains("MULTICHANNEL"));
        assert!(s.contains("6000.0000"));
        assert!(!s.contains("secret"));
    }

    #[test]
    fn headpose_keeps_latest_event() {
        let b = b"0x01000002) Test Buds | BT | type: android.sensor.head_tracker(37) | perm: n/a\nTest Buds: last 2 events\n\t 1 (ts=10.1, wall=12:00:00) 0.10, 0.20, 0.30, 0.00, 0.00, 0.00,\n\t 2 (ts=10.2, wall=12:00:01) -0.15, -0.69, -2.95, 0.11, 0.12, 0.19,\nOther\n";
        let out = parsers::headpose(b);
        let s = String::from_utf8_lossy(&out);
        assert!(s.contains("-0.15"));
        assert!(s.contains("name=Test Buds"));
    }

    #[test]
    fn audio_name_checks_music_roots_and_extensions() {
        assert!(parsers::audio_name(
            "/sdcard/Music/a.flac",
            "/sdcard/Music/"
        ));
        assert!(parsers::audio_name("/mnt/usb/a.mp3", "/sdcard/Music/"));
        assert!(!parsers::audio_name(
            "/mnt/expand/1/a.m4a",
            "/sdcard/Music/"
        ));
        assert!(!parsers::audio_name(
            "/sdcard/Music/a.txt",
            "/sdcard/Music/"
        ));
    }

    #[test]
    fn config_save_conf_updates_one_key_atomically() {
        let dir = std::env::temp_dir().join(format!("audioinfo_rs_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.conf");
        std::fs::write(&path, "# keep\nAC4_IMS=0\nAC4_TUNE=2\n").unwrap();
        config::save_conf(path.to_str().unwrap(), "AC4_IMS", "1");
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text, "# keep\nAC4_IMS=1\nAC4_TUNE=2\n");
        assert!(!path.with_extension("conf.tmp").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
