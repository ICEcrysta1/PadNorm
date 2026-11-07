//! 十字键，各方向独立识别斜向状态。

pub mod down;
pub mod left;
pub mod right;
pub mod up;

use super::super::InputReport;

/// 一次写入四个方向；相反方向抵消，垂直和水平两个轴独立处理。
pub(crate) fn set(report: &mut InputReport, [up, right, down, left]: [bool; 4]) {
    let vertical = i8::from(down) - i8::from(up);
    let horizontal = i8::from(right) - i8::from(left);
    let hat = match (horizontal, vertical) {
        (0, -1) => 0,
        (1, -1) => 1,
        (1, 0) => 2,
        (1, 1) => 3,
        (0, 1) => 4,
        (-1, 1) => 5,
        (-1, 0) => 6,
        (-1, -1) => 7,
        _ => 8,
    };
    report.as_bytes_mut()[8] = (report.as_bytes()[8] & 0xf0) | hat;
}
