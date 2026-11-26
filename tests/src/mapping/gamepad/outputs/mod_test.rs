//! 将测试内合成的协议帧和控件值组合成映射测试输入。

use super::xbox::{OutputReport, decode_i16, mask};
use crate::mapping::gamepad::{
    GamepadButton, Input, RawInput,
    device::models::{DeviceKind, XBOX_TRIGGER_THRESHOLD},
};
use padnorm_plugin_api::{ButtonState, StickInput};

pub(crate) use crate::mapping::gamepad::inputs::dualsense as dualsense_input;

pub(crate) fn xbox_input(report: &OutputReport) -> Input {
    let mut raw = RawInput::default();
    for &button in DeviceKind::Xbox360.output_buttons() {
        let value = match button {
            GamepadButton::LeftTrigger => report.left_trigger,
            GamepadButton::RightTrigger => report.right_trigger,
            _ => {
                if report.buttons & mask(button) != 0 {
                    255
                } else {
                    0
                }
            }
        };
        button.insert(
            &mut raw,
            ButtonState {
                pressed: value > XBOX_TRIGGER_THRESHOLD,
                value,
            },
        );
    }
    raw.sticks = [report.left_stick, report.right_stick].map(|position| {
        Some(StickInput {
            position: position.map(decode_i16),
        })
    });
    Input {
        raw,
        touched: [false; 2],
    }
}
