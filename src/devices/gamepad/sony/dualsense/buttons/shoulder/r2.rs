//! R2。

use crate::devices::gamepad::sony::dualsense::InputReport;

/// 直接读取物理报告中的按键位。
pub fn pressed(report: &InputReport) -> bool {
    report.as_bytes()[9] & 0x08 != 0
}

/// 仅修改本按键位，保留报告中的其他字段。
pub(crate) fn set(report: &mut InputReport, pressed: bool) {
    let byte = &mut report.as_bytes_mut()[9];
    *byte = (*byte & !0x08) | if pressed { 0x08 } else { 0 };
}

/// 扳机原始行程，0..=255；不调整阈值或响应曲线。
pub fn value(report: &InputReport) -> u8 {
    report.as_bytes()[6]
}

/// 写入映射后的扳机行程。
pub(crate) fn set_value(report: &mut InputReport, value: u8) {
    report.as_bytes_mut()[6] = value;
}
