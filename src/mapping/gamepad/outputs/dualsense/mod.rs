//! 将抽象输出叠加到同型号 DualSense 原始报告，保留其他字段。

use super::quantize;
use crate::mapping::gamepad::Axis;
use crate::mapping::gamepad::GamepadButton;
use crate::mapping::gamepad::GamepadOutput;
use crate::mapping::gamepad::inputs::Report;
use crate::mapping::gamepad::inputs::decode_stick;
use padnorm_plugin_api::StickOutput;

#[cfg(windows)]
mod native;
#[cfg(windows)]
pub(crate) use native::NativeDevice;

pub(crate) fn encode(
    source: &Report,
    controls: &[GamepadButton],
    output: &GamepadOutput,
) -> Report {
    use GamepadButton::*;

    let mut report = *source;
    let directions = [DpadUp, DpadRight, DpadDown, DpadLeft];
    for &button in controls {
        if !directions.contains(&button) {
            report.set_button(button, output.button(button).pressed);
        }
    }
    let mapped = directions.map(|button| output.button(button).pressed);
    if mapped != directions.map(|button| source.pressed(button)) {
        report.set_dpad(mapped);
    }
    let [left, right] =
        [Axis::LeftStick, Axis::RightStick].map(|axis| encode_position(output.stick(axis)));
    report.set_axes(
        left,
        right,
        [
            output.button(LeftTrigger).value,
            output.button(RightTrigger).value,
        ],
    );
    report.suppress_contacts(output.suppress_touch);
    report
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
