//! 移植自 `app/src/org/lunaris/dolby/headtrack/ChannelLayout.java`。
//! 标准杜比全景声 / ITU-R BS.2051 声道 3D 球面位置映射，纯 std 零依赖。
//! 坐标系（右手系，听者居原点）：+X 右，+Y 上，-Z 正前（中置 C）。

use crate::quat_math::{java_max_f32, java_min_f32};

pub const TIER_BED: i32 = 0;
pub const TIER_HEIGHT: i32 = 1;
pub const TIER_LFE: i32 = 2;

pub const BIT_FL: u64 = 0x00001;
pub const BIT_FR: u64 = 0x00002;
pub const BIT_FC: u64 = 0x00004;
pub const BIT_LFE: u64 = 0x00008;
pub const BIT_BL: u64 = 0x00010;
pub const BIT_BR: u64 = 0x00020;
pub const BIT_SL: u64 = 0x00200;
pub const BIT_SR: u64 = 0x00400;
pub const BIT_TFL: u64 = 0x01000;
pub const BIT_TFC: u64 = 0x02000;
pub const BIT_TFR: u64 = 0x04000;
pub const BIT_TBL: u64 = 0x08000;
pub const BIT_TBC: u64 = 0x10000;
pub const BIT_TBR: u64 = 0x20000;
pub const BIT_TSL: u64 = 0x40000;
pub const BIT_TSR: u64 = 0x80000;

pub const MASK_7_1_4: u64 = BIT_FL
    | BIT_FR
    | BIT_FC
    | BIT_LFE
    | BIT_BL
    | BIT_BR
    | BIT_SL
    | BIT_SR
    | BIT_TFL
    | BIT_TFR
    | BIT_TBL
    | BIT_TBR; // 0x2d63f

const TOP_BITS: u64 =
    0x800 | 0x1000 | 0x2000 | 0x4000 | 0x8000 | 0x10000 | 0x20000 | 0x40000 | 0x80000;

#[derive(Clone, Debug)]
pub struct Speaker {
    pub bit: u64,
    pub code: String,
    pub zh_name: String,
    pub en_name: String,
    pub azimuth_deg: f32,
    pub elevation_deg: f32,
    pub tier: i32,
    pub ux: f32,
    pub uy: f32,
    pub uz: f32,
    pub active: bool,
}

impl Speaker {
    pub fn new(
        bit: u64,
        code: &str,
        zh_name: &str,
        en_name: &str,
        azimuth_deg: f32,
        elevation_deg: f32,
        tier: i32,
        active: bool,
    ) -> Self {
        // Java: double az = Math.toRadians(azimuthDeg); double el = Math.toRadians(elevationDeg);
        let az = f64::from(azimuth_deg).to_radians();
        let el = f64::from(elevation_deg).to_radians();
        let cos_el = el.cos();
        Self {
            bit,
            code: code.to_string(),
            zh_name: zh_name.to_string(),
            en_name: en_name.to_string(),
            azimuth_deg,
            elevation_deg,
            tier,
            ux: (az.sin() * cos_el) as f32,
            uy: el.sin() as f32,
            uz: (-az.cos() * cos_el) as f32,
            active,
        }
    }

    /// 对应 Java 包可见的 `Speaker.withActive(boolean)`。
    pub fn with_active(&self, on: bool) -> Self {
        Self::new(
            self.bit,
            &self.code,
            &self.zh_name,
            &self.en_name,
            self.azimuth_deg,
            self.elevation_deg,
            self.tier,
            on,
        )
    }
}

fn reference_7_1_4() -> Vec<Speaker> {
    vec![
        Speaker::new(
            BIT_FL,
            "L",
            "左前",
            "Front Left",
            -30.0,
            0.0,
            TIER_BED,
            true,
        ),
        Speaker::new(BIT_FC, "C", "中置", "Center", 0.0, 0.0, TIER_BED, true),
        Speaker::new(
            BIT_FR,
            "R",
            "右前",
            "Front Right",
            30.0,
            0.0,
            TIER_BED,
            true,
        ),
        Speaker::new(
            BIT_LFE,
            "LFE",
            "低音炮",
            "Subwoofer (LFE)",
            0.0,
            -20.0,
            TIER_LFE,
            true,
        ),
        Speaker::new(
            BIT_SL,
            "Ls",
            "左侧环绕",
            "Side Left",
            -95.0,
            0.0,
            TIER_BED,
            true,
        ),
        Speaker::new(
            BIT_SR,
            "Rs",
            "右侧环绕",
            "Side Right",
            95.0,
            0.0,
            TIER_BED,
            true,
        ),
        Speaker::new(
            BIT_BL,
            "Lb",
            "左后环绕",
            "Back Left",
            -138.0,
            0.0,
            TIER_BED,
            true,
        ),
        Speaker::new(
            BIT_BR,
            "Rb",
            "右后环绕",
            "Back Right",
            138.0,
            0.0,
            TIER_BED,
            true,
        ),
        Speaker::new(
            BIT_TFL,
            "TFL",
            "左前天空",
            "Top Front Left",
            -42.0,
            42.0,
            TIER_HEIGHT,
            true,
        ),
        Speaker::new(
            BIT_TFR,
            "TFR",
            "右前天空",
            "Top Front Right",
            42.0,
            42.0,
            TIER_HEIGHT,
            true,
        ),
        Speaker::new(
            BIT_TBL,
            "TBL",
            "左后天空",
            "Top Back Left",
            -135.0,
            42.0,
            TIER_HEIGHT,
            true,
        ),
        Speaker::new(
            BIT_TBR,
            "TBR",
            "右后天空",
            "Top Back Right",
            135.0,
            42.0,
            TIER_HEIGHT,
            true,
        ),
    ]
}

fn extra_heights() -> Vec<Speaker> {
    vec![
        Speaker::new(
            BIT_TFC,
            "TFC",
            "正前天空",
            "Top Front Center",
            0.0,
            45.0,
            TIER_HEIGHT,
            true,
        ),
        Speaker::new(
            BIT_TBC,
            "TBC",
            "正后天空",
            "Top Back Center",
            180.0,
            45.0,
            TIER_HEIGHT,
            true,
        ),
        Speaker::new(
            BIT_TSL,
            "TSL",
            "左侧天空",
            "Top Side Left",
            -90.0,
            45.0,
            TIER_HEIGHT,
            true,
        ),
        Speaker::new(
            BIT_TSR,
            "TSR",
            "右侧天空",
            "Top Side Right",
            90.0,
            45.0,
            TIER_HEIGHT,
            true,
        ),
    ]
}

pub fn reference_7_1_4_speakers() -> Vec<Speaker> {
    reference_7_1_4()
}

/// 按当前音频流声道掩码生成 3D 声道列表；mask == 0 或高 2 位非零时回退 7.1.4 参考布局。
pub fn from_mask(mask: u64) -> Vec<Speaker> {
    let demo_default = mask == 0 || (((mask >> 30) & 3) != 0);
    let bits = if demo_default {
        MASK_7_1_4
    } else {
        mask & 0x3fff_ffff
    };
    let is_51_back_only =
        !demo_default && (bits & (BIT_BL | BIT_BR)) != 0 && (bits & (BIT_SL | BIT_SR)) == 0;

    let mut list = Vec::with_capacity(14);
    for r in reference_7_1_4() {
        let on = (bits & r.bit) != 0;
        if is_51_back_only && (r.bit == BIT_BL || r.bit == BIT_BR) {
            let az = if r.bit == BIT_BL { -110.0 } else { 110.0 };
            list.push(Speaker::new(
                r.bit,
                if r.bit == BIT_BL { "Ls" } else { "Rs" },
                if r.bit == BIT_BL {
                    "左环绕"
                } else {
                    "右环绕"
                },
                if r.bit == BIT_BL {
                    "Surround Left"
                } else {
                    "Surround Right"
                },
                az,
                0.0,
                TIER_BED,
                true,
            ));
        } else {
            list.push(r.with_active(on));
        }
    }
    for ex in extra_heights() {
        if (bits & ex.bit) != 0 {
            list.push(ex.with_active(true));
        }
    }
    list
}

/// 简洁制式名，如 "7.1.4"、"5.1"、"2.0"。
pub fn layout_label(mask: u64) -> String {
    if mask == 0 {
        return "7.1.4".to_string();
    }
    if ((mask >> 30) & 3) != 0 {
        let n = (mask & 0x3fff_ffff).count_ones() as i32;
        return if n > 0 {
            format!("{n}ch")
        } else {
            "7.1.4".to_string()
        };
    }
    let m = mask & 0x3fff_ffff;
    let total = m.count_ones() as i32;
    if total <= 0 {
        return "7.1.4".to_string();
    }
    let lfe = (m & 0x800008).count_ones() as i32;
    let top = (m & TOP_BITS).count_ones() as i32;
    let bed = total - lfe - top;
    if total == 1 {
        return "1.0".to_string();
    }
    if top > 0 {
        format!("{bed}.{lfe}.{top}")
    } else {
        format!("{bed}.{lfe}")
    }
}

/// 能否锁定朝向：LFE 没有方向感，只高亮不锁定。
pub fn lockable(sp: Option<&Speaker>) -> bool {
    match sp {
        Some(s) => s.tier != TIER_LFE,
        None => false,
    }
}

/// 面向该声道的头部偏航（度），结果在 (-180, 180]。
pub fn face_yaw_deg(sp: &Speaker) -> f32 {
    let mut d = -sp.azimuth_deg % 360.0;
    if d > 180.0 {
        d -= 360.0;
    }
    if d <= -180.0 {
        d += 360.0;
    }
    d
}

/// 面向该声道的头部俯仰（度），限制在 ±45°。与 quat_math 同源的 Java Math.min/max 语义。
pub fn face_pitch_deg(sp: &Speaker) -> f32 {
    java_max_f32(-45.0, java_min_f32(45.0, sp.elevation_deg))
}

pub fn tier_counts(mask: u64) -> [i32; 3] {
    let m = if mask == 0 || (((mask >> 30) & 3) != 0) {
        MASK_7_1_4
    } else {
        mask & 0x3fff_ffff
    };
    let lfe = (m & 0x800008).count_ones() as i32;
    let top = (m & TOP_BITS).count_ones() as i32;
    let bed = (m.count_ones() as i32 - lfe - top).max(0);
    [bed, lfe, top]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_table_shape() {
        let r = reference_7_1_4();
        assert_eq!(r.len(), 12);
        assert_eq!(extra_heights().len(), 4);
        assert_eq!(MASK_7_1_4, 0x2d63f);
        assert_eq!(r[0].code, "L");
        assert_eq!(r[11].code, "TBR");
    }

    #[test]
    fn from_mask_zero_and_demo_fallback() {
        let d = from_mask(0);
        assert_eq!(d.len(), 12);
        assert!(d.iter().all(|s| s.active));
        assert_eq!(from_mask(1 << 30).len(), 12);
    }

    #[test]
    fn from_mask_51_back_only_relocates_surround() {
        let list = from_mask(BIT_FL | BIT_FR | BIT_FC | BIT_LFE | BIT_BL | BIT_BR);
        assert_eq!(list.len(), 12);
        let bl = list.iter().find(|s| s.bit == BIT_BL).unwrap();
        assert_eq!(bl.azimuth_deg, -110.0);
        assert_eq!(bl.code, "Ls");
        assert!(bl.active);
    }

    #[test]
    fn layout_label_boundaries() {
        assert_eq!(layout_label(0), "7.1.4");
        assert_eq!(layout_label(BIT_FC), "1.0");
        assert_eq!(layout_label(BIT_FL | BIT_FR), "2.0");
        assert_eq!(layout_label(1 << 31), "7.1.4");
        assert_eq!(layout_label((1 << 30) | BIT_FL), "1ch");
    }

    #[test]
    fn face_angles_and_lockable() {
        let lfe = &reference_7_1_4()[3];
        assert!(!lockable(Some(lfe)));
        assert!(!lockable(None));
        assert_eq!(face_yaw_deg(&reference_7_1_4()[0]), 30.0);
        assert_eq!(face_pitch_deg(lfe), -20.0);
        assert_eq!(face_pitch_deg(&reference_7_1_4()[8]), 42.0);
    }

    #[test]
    fn tier_counts_basic() {
        assert_eq!(tier_counts(0), [7, 1, 4]);
        assert_eq!(tier_counts(BIT_FL | BIT_FR | BIT_LFE), [2, 1, 0]);
    }
}
