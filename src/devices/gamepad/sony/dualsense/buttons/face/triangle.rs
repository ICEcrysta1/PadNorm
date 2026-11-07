//! 三角形。

use crate::devices::gamepad::sony::dualsense::InputReport;

/// 直接读取物理报告中的按键位。
pub fn pressed(report: &InputReport) -> bool {
    report.as_bytes()[8] & 0x80 != 0
}

/// 仅修改本按键位，保留报告中的其他字段。
pub(crate) fn set(report: &mut InputReport, pressed: bool) {
    let byte = &mut report.as_bytes_mut()[8];
    *byte = (*byte & !0x80) | if pressed { 0x80 } else { 0 };
}
