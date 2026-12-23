//! 移植自 `app/src/org/lunaris/dolby/headtrack/SpatialStatus.java`。
//! 解析 dumpsys media.audio_policy 里的 Spatializer 状态头，纯 std 零依赖。
//! 7 个 Java Pattern 以等价的逐字符扫描复刻（左起首个匹配、ASCII \s、贪婪字符类），
//! 不引入 regex crate。

#[derive(Clone, Debug, PartialEq)]
pub struct SpatialStatus {
    pub spatial_enabled: bool,
    pub head_tracking_supported: bool,
    pub head_tracking_enabled: bool,
    pub head_tracking_active: bool,
    pub active_tracks: i32,
    pub head_sensor_handle: i32,
    pub desired_mode: String,
    pub actual_mode: String,
    pub auto_recenter_window_ms: i64,
    pub auto_recenter_threshold_rad: f32,
    pub last_recenter_event: String,
}

impl Default for SpatialStatus {
    fn default() -> Self {
        Self::new()
    }
}

impl SpatialStatus {
    pub fn new() -> Self {
        Self {
            spatial_enabled: false,
            head_tracking_supported: false,
            head_tracking_enabled: false,
            head_tracking_active: false,
            active_tracks: 0,
            head_sensor_handle: -1,
            desired_mode: "DISABLED".to_string(),
            actual_mode: "DISABLED".to_string(),
            auto_recenter_window_ms: 6000,
            // 权威来源：SpatialStatus.java:17 `0.18326f`，JDK Float.floatToIntBits = 0x3e3ba882
            // （与 headtrack_logic_golden.tsv 的 statusParse 默认位模式一致）。
            auto_recenter_threshold_rad: 0.18326_f32,
            last_recenter_event: String::new(),
        }
    }

    /// 决定 Dock 栏是否应该出现头部追踪入口。
    pub fn should_show_dock(&self) -> bool {
        self.spatial_enabled && (self.head_tracking_enabled || self.head_tracking_active)
    }

    pub fn parse(dump: Option<&str>) -> Self {
        let mut st = Self::new();
        let dump = match dump {
            Some(d) if !d.is_empty() => d,
            _ => return st,
        };
        for raw in dump.split('\n') {
            let line = java_trim(raw);
            if line.is_empty() {
                continue;
            }
            // mLevel:\s*([A-Z0-9_]+)
            if let Some(v) = find_group(&line, "mLevel:", false, is_upper_word) {
                st.spatial_enabled = v != "NONE";
            }
            if line.contains("mSupportsHeadTracking:") {
                st.head_tracking_supported = line.contains("true");
            }
            // Desired:\s*([A-Z0-9_]+)
            if let Some(v) = find_group(&line, "Desired:", false, is_upper_word) {
                st.desired_mode = v.to_string();
                st.head_tracking_enabled = is_tracking_mode(&st.desired_mode);
            }
            // Actual:?\s*([A-Z0-9_]+)
            if let Some(v) = find_group(&line, "Actual", true, is_upper_word) {
                st.actual_mode = v.to_string();
                st.head_tracking_active = is_tracking_mode(&st.actual_mode);
            }
            // Num Active Tracks:\s*(\d+)
            if let Some(v) = find_group(&line, "Num Active Tracks:", false, is_ascii_digit) {
                // Java: Integer.parseInt(group) 无 try/catch，溢出会抛 NumberFormatException；
                // Rust 侧选择忽略溢出并保留原值，避免库内 panic（fixture 不覆盖 >i32::MAX）。
                if let Ok(n) = v.parse::<i32>() {
                    st.active_tracks = n;
                }
            }
            // HeadSensorHandle:\s*0x([0-9a-fA-F]+)
            if let Some(pos) = line.find("HeadSensorHandle:") {
                let rest = &line[pos + "HeadSensorHandle:".len()..];
                let rest = skip_java_ws(rest);
                if let Some(hex) = rest.strip_prefix("0x") {
                    if let Some(digits) = take_while_nonempty(hex, is_ascii_hex) {
                        if let Some(v) = parse_java_long_hex(digits) {
                            st.head_sensor_handle = (v as u32) as i32;
                        }
                    }
                }
            }
            // autoRecenterWindowDuration:\s*([0-9.]+)
            if let Some(v) =
                find_group(&line, "autoRecenterWindowDuration:", false, is_digit_or_dot)
            {
                if let Ok(d) = v.parse::<f64>() {
                    // Java 窄化 double→long 与 Rust as i64 同为饱和转换
                    let ms = d as i64;
                    if (1000..=30000).contains(&ms) {
                        st.auto_recenter_window_ms = ms;
                    }
                }
            }
            // autoRecenterRotationalThreshold:\s*([0-9.]+)
            if let Some(v) = find_group(
                &line,
                "autoRecenterRotationalThreshold:",
                false,
                is_digit_or_dot,
            ) {
                if let Ok(f) = v.parse::<f32>() {
                    if f > 0.02 && f < 1.5 {
                        st.auto_recenter_threshold_rad = f;
                    }
                }
            }
            if let Some(rest) = line.strip_prefix("LastRecenterHead:") {
                st.last_recenter_event = java_trim(rest).to_string();
            }
        }
        st
    }
}

fn is_tracking_mode(mode: &str) -> bool {
    mode != "DISABLED"
        && mode != "STATIC"
        && mode != "OTHER"
        && (mode.contains("RELATIVE") || mode.contains("WORLD") || mode.contains("SCREEN"))
}

/// Java `String.trim()`：去掉所有 <= U+0020 的字符（不同于 Rust 的 Unicode trim）。
fn java_trim(s: &str) -> &str {
    let bytes = s.as_bytes();
    let mut lo = 0;
    while lo < bytes.len() && bytes[lo] <= b' ' {
        lo += 1;
    }
    let mut hi = bytes.len();
    while hi > lo && bytes[hi - 1] <= b' ' {
        hi -= 1;
    }
    &s[lo..hi]
}

fn is_java_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

fn skip_java_ws(s: &str) -> &str {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() && is_java_ws(bytes[i]) {
        i += 1;
    }
    &s[i..]
}

fn is_upper_word(b: u8) -> bool {
    b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_'
}

fn is_ascii_digit(b: u8) -> bool {
    b.is_ascii_digit()
}

fn is_digit_or_dot(b: u8) -> bool {
    b.is_ascii_digit() || b == b'.'
}

fn is_ascii_hex(b: u8) -> bool {
    b.is_ascii_hexdigit()
}

fn take_while_nonempty(s: &str, pred: fn(u8) -> bool) -> Option<&str> {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() && pred(bytes[i]) {
        i += 1;
    }
    if i > 0 { Some(&s[..i]) } else { None }
}

/// 复刻 `Pattern.find()`：在行内找最左的 needle（可后置可选冒号）+ `\s*` + 贪婪字符类。
fn find_group<'a>(
    line: &'a str,
    needle: &str,
    optional_colon: bool,
    pred: fn(u8) -> bool,
) -> Option<&'a str> {
    for (pos, _) in line.match_indices(needle) {
        let mut rest = &line[pos + needle.len()..];
        if optional_colon {
            rest = rest.strip_prefix(':').unwrap_or(rest);
        }
        rest = skip_java_ws(rest);
        if let Some(g) = take_while_nonempty(rest, pred) {
            return Some(g);
        }
    }
    None
}

/// Java `Long.parseLong(s, 16)`：接受最多 63 位无符号十六进制，溢出返回 None。
fn parse_java_long_hex(s: &str) -> Option<u64> {
    let mut v: u64 = 0;
    for b in s.bytes() {
        let d = (b as char).to_digit(16)? as u64;
        if v > (i64::MAX as u64 - d) / 16 {
            return None;
        }
        v = v * 16 + d;
    }
    Some(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_java_field_initializers() {
        let s = SpatialStatus::new();
        assert_eq!(s.head_sensor_handle, -1);
        assert_eq!(s.desired_mode, "DISABLED");
        assert_eq!(s.actual_mode, "DISABLED");
        assert_eq!(s.auto_recenter_window_ms, 6000);
        assert_eq!(s.auto_recenter_threshold_rad.to_bits(), 0x3e3b_a882);
        assert!(s.last_recenter_event.is_empty());
        assert!(!s.should_show_dock());
    }

    #[test]
    fn null_and_empty_dump() {
        assert_eq!(SpatialStatus::parse(None), SpatialStatus::new());
        assert_eq!(SpatialStatus::parse(Some("")), SpatialStatus::new());
    }

    #[test]
    fn parse_full_dump() {
        let dump = "\n  mLevel: HEAD_TRACKING \n mSupportsHeadTracking: true\n Desired: WORLD_RELATIVE\n Actual: SCREEN_RELATIVE\n Num Active Tracks: 3\n HeadSensorHandle: 0x7F000001\n autoRecenterWindowDuration: 8000.0\n autoRecenterRotationalThreshold: 0.25\n LastRecenterHead: 2026-12-23 12:00:00 \n";
        let s = SpatialStatus::parse(Some(dump));
        assert!(s.spatial_enabled);
        assert!(s.head_tracking_supported);
        assert!(s.head_tracking_enabled);
        assert!(s.head_tracking_active);
        assert_eq!(s.active_tracks, 3);
        assert_eq!(s.head_sensor_handle, 0x7f00_0001_u32 as i32);
        assert_eq!(s.auto_recenter_window_ms, 8000);
        assert_eq!(s.auto_recenter_threshold_rad, 0.25);
        assert_eq!(s.last_recenter_event, "2026-12-23 12:00:00");
        assert!(s.should_show_dock());
    }

    #[test]
    fn actual_without_colon_and_tracking_mode_filter() {
        let s = SpatialStatus::parse(Some("Actual WORLD_RELATIVE\nDesired: STATIC"));
        assert_eq!(s.actual_mode, "WORLD_RELATIVE");
        assert!(s.head_tracking_active);
        assert!(!s.head_tracking_enabled);
        let s2 = SpatialStatus::parse(Some("Desired: OTHER\nActual: DISABLED"));
        assert!(!s2.head_tracking_enabled);
        assert!(!s2.head_tracking_active);
    }

    #[test]
    fn invalid_numbers_keep_defaults() {
        let s = SpatialStatus::parse(Some(
            "HeadSensorHandle: 0x8000000000000000\nautoRecenterWindowDuration: 999.0\nautoRecenterRotationalThreshold: 2.0\nautoRecenterWindowDuration: 1.2.3\n",
        ));
        assert_eq!(s.head_sensor_handle, -1);
        assert_eq!(s.auto_recenter_window_ms, 6000);
        assert_eq!(s.auto_recenter_threshold_rad, 0.18326);
    }

    #[test]
    fn java_trim_ascii_only() {
        assert_eq!(
            java_trim(" \t\u{3000}abc\u{3000}\r "),
            "\u{3000}abc\u{3000}"
        );
    }
}
