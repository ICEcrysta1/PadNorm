//! 将测试内合成的协议帧和控件值组合成映射测试输入。

use super::{
    dualsense::{Report, decode_stick},
    xbox::{BUTTONS, OutputReport, decode_i16, mask},
};
use crate::mapping::gamepad::{GamepadButton, Input, device::models::XBOX_TRIGGER_THRESHOLD};
use padnorm_plugin_api::{ButtonState, InputState, Stick, StickInput};

pub(crate) fn dualsense_input(report: &Report, controls: &[GamepadButton]) -> Input {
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

pub(crate) fn xbox_input(report: &OutputReport) -> Input {
    let mut raw = InputState::default();
    for &button in BUTTONS {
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
    for (id, position) in [
        (Stick::Left, report.left_stick),
        (Stick::Right, report.right_stick),
    ] {
        raw.sticks.insert(
            id,
            StickInput {
                position: position.map(decode_i16),
            },
        );
    }
    Input {
        raw,
        touched: [false; 2],
    }
}
