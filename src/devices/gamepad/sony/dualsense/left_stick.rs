//! 左摇杆原始坐标。

use super::InputReport;

/// 原始 X/Y 各为 0..=255，不施加死区或中心校正。
pub fn position(report: &InputReport) -> [u8; 2] {
    [report.as_bytes()[1], report.as_bytes()[2]]
}
