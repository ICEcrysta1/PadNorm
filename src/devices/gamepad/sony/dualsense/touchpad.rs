//! 两个原始触点；滑动方向由连续坐标表达，不合成方向按键。

use super::InputReport;

/// 原始触点身份、活动状态及 12 位坐标。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Contact {
    pub id: u8,
    pub active: bool,
    pub x: u16,
    pub y: u16,
}

/// 保留两个触点的独立 ID；不缩放、限幅或重新编号。
pub fn contacts(report: &InputReport) -> [Contact; 2] {
    let bytes = report.as_bytes();
    [33, 37].map(|offset| Contact {
        id: bytes[offset] & 0x7f,
        active: bytes[offset] & 0x80 == 0,
        x: u16::from(bytes[offset + 1]) | (u16::from(bytes[offset + 2] & 0x0f) << 8),
        y: u16::from(bytes[offset + 2] >> 4) | (u16::from(bytes[offset + 3]) << 4),
    })
}
