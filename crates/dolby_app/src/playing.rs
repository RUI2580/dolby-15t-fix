//! `AudioDump.Playing`：一路正在出声的声音及其输出（Java 16 字段完整对齐）。
//! `channels` 在此定义；`AudioDump.parse` 的填充逻辑见 `crate::audio_dump::parse`（2H-7-9）。

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Playing {
    /// 0 混音 1 直通 4 硬件解码 5 低延迟 7 空间音频 8 比特直出
    pub thread_type: i32,
    /// 输出采样率
    pub thread_rate: i32,
    /// 输出位深格式
    pub hal_format: i32,
    /// 输出声道
    pub hal_mask: i64,
    /// 输出设备（音频服务的编号）
    pub devices: i64,
    pub pid: i32,
    pub uid: i32,
    pub session: i32,
    /// 音轨在音频服务里的编号
    pub id: i32,
    /// 混音口
    pub port: i32,
    /// 这路声音的格式
    pub format: i32,
    /// 这路声音的声道
    pub mask: i64,
    /// 这路声音的采样率
    pub rate: i32,
    pub usage: i32,
    pub muted: bool,
    /// 这个输出上有没有杜比音效
    pub dap: bool,
}

impl Playing {
    /// Java `AudioDump.channels(long mask)`：按编号排的声道先清高 2 位，再数低 30 位。
    pub fn channels(mask: i64) -> i32 {
        let mut m = mask as u64;
        if ((m >> 30) & 3) == 2 {
            m &= 0x3fff_ffff;
        }
        (m & 0x3fff_ffff).count_ones() as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_fields_are_zero() {
        let p = Playing::default();
        assert_eq!(p.thread_type, 0);
        assert_eq!(p.format, 0);
        assert_eq!(p.mask, 0);
        assert!(!p.dap);
        assert!(!p.muted);
    }

    #[test]
    fn channels_matches_java_bitcount() {
        assert_eq!(Playing::channels(0), 0);
        assert_eq!(Playing::channels(0x3), 2);
        // 7.1.4：低 30 位中 12 个置位
        assert_eq!(Playing::channels(0x3fff_fffe), 29);
        // 高 2 位 == 2（按编号排的声道）时清掉低 30 位之外的高位影响
        assert_eq!(Playing::channels(0x8000_0000_0000_0003u64 as i64), 2);
    }
}
