//! 把 DualSense 的 SDL HID 原包转换为抽象输入。

use super::super::{
    GamepadButton, Input,
    outputs::dualsense::{Report, decode_stick},
};
use padnorm_plugin_api::{ButtonState, InputState, Stick, StickInput};

pub(crate) fn dualsense(report: &Report, controls: &[GamepadButton]) -> Input {
    let mut raw = InputState::default();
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
    for (id, position) in [
        (Stick::Left, [report.as_bytes()[1], report.as_bytes()[2]]),
        (Stick::Right, [report.as_bytes()[3], report.as_bytes()[4]]),
    ] {
        let [x, y] = position.map(decode_stick);
        raw.sticks.insert(id, StickInput { position: [x, -y] });
    }
    let mut touched = [false; 2];
    for side in report.contact_sides().into_iter().flatten() {
        touched[side] = true;
    }
    Input { raw, touched }
}
