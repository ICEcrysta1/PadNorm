//! 十字键上。

use crate::devices::gamepad::sony::dualsense::InputReport;

/// 原始 hat 的斜向同时具有两个方向，不重写 hat 值。
pub fn pressed(report: &InputReport) -> bool {
    matches!(report.as_bytes()[8] & 0x0f, 0 | 1 | 7)
}
