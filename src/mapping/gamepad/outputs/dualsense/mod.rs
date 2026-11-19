//! 将抽象输出叠加到同型号 DualSense 原始报告，保留其他字段。

use super::quantize;
use crate::mapping::gamepad::{
    GamepadButton, GamepadOutput,
    reports::dualsense::{InputReport, decode_stick},
};
use padnorm_plugin_api::StickOutput;

#[cfg(windows)]
mod native;
#[cfg(windows)]
pub(crate) use native::{NativeDevice, RawCallbacks};

// 蓝牙来源使用内置虚拟 USB 布局，端点按 1ms 轮询。
#[cfg(windows)]
pub(in crate::mapping::gamepad) const BLUETOOTH_ENDPOINT: (u32, u8) = (2, 1);

impl InputReport {
    pub(crate) fn encode(&self, controls: &[GamepadButton], output: &GamepadOutput) -> Self {
        use GamepadButton::*;
        let mut report = *self;
        let directions = [DpadUp, DpadRight, DpadDown, DpadLeft];
        for &button in controls {
            if !directions.contains(&button) {
                report.set_button(button, output.button(button).pressed);
            }
        }
        let mapped = directions.map(|button| output.button(button).pressed);
        if mapped != directions.map(|button| self.pressed(button)) {
            set_dpad(&mut report, mapped);
        }
        let [left, right] = output.sticks.map(encode_position);
        let bytes = report.as_bytes_mut();
        bytes[1..7].copy_from_slice(&[
            left[0],
            left[1],
            right[0],
            right[1],
            output.button(LeftTrigger).value,
            output.button(RightTrigger).value,
        ]);
        for (index, side) in self.contact_sides().into_iter().enumerate() {
            if side.is_some_and(|side| output.suppress_touch[side]) {
                bytes[33 + index * 4] |= 0x80;
            }
        }
        report
    }
}

/// 一次写入四个方向；相反方向抵消，垂直和水平两个轴独立处理。
fn set_dpad(report: &mut InputReport, [up, right, down, left]: [bool; 4]) {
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

pub(crate) fn encode_position(output: StickOutput) -> [u8; 2] {
    quantize(
        output,
        |[x, y], inward| [x, -y].map(|value| encode_stick(value, inward)),
        |position| position.map(decode_stick),
    )
}

fn encode_stick(value: f64, inward: bool) -> u8 {
    let offset = value * if value < 0.0 { 128.0 } else { 127.0 };
    // 需要收回圆内的坐标向中心量化，其余坐标保持最近整数舍入。
    let offset = if inward {
        offset.trunc()
    } else {
        offset.round()
    };
    (128.0 + offset) as u8
}

#[cfg(test)]
#[path = "../../../../../tests/src/mapping/gamepad/outputs/dualsense/mod_test.rs"]
mod tests;
