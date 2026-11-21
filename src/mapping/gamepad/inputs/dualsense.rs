//! 把 DualSense 的 SDL HID 原包转换为抽象输入。

use super::super::{
    GamepadButton, Input, RawInput,
    outputs::dualsense::{Report, decode_stick},
};
use padnorm_plugin_api::{ButtonState, StickInput};

pub(crate) fn dualsense(report: &Report, controls: &[GamepadButton]) -> Input {
    let mut raw = RawInput::default();
    for &button in controls {
        let pressed = report.pressed(button);
        let value = match button {
            GamepadButton::LeftTrigger => report.as_bytes()[5],
            GamepadButton::RightTrigger => report.as_bytes()[6],
            _ => {
                if pressed {
                    255
                } else {
                    0
                }
            }
        };
        button.insert(&mut raw, ButtonState { pressed, value });
    }
    raw.sticks = [
        [report.as_bytes()[1], report.as_bytes()[2]],
        [report.as_bytes()[3], report.as_bytes()[4]],
    ]
    .map(|position| {
        let [x, y] = position.map(decode_stick);
        Some(StickInput { position: [x, -y] })
    });
    let mut touched = [false; 2];
    for side in report.contact_sides().into_iter().flatten() {
        touched[side] = true;
    }
    Input { raw, touched }
}
