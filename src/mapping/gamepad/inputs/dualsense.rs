//! 将已整理的 DualSense 原始报告解码为统一输入。

use crate::mapping::gamepad::{
    GamepadButton, Input,
    reports::dualsense::{InputReport, decode_stick},
};
use padnorm_plugin_api::{ButtonState, InputState, Stick, StickInput};

impl InputReport {
    pub(crate) fn decode(&self, controls: &[GamepadButton]) -> Input {
        let mut raw = InputState::default();
        for &button in controls {
            let pressed = self.pressed(button);
            let value = match button {
                GamepadButton::LeftTrigger => self.as_bytes()[5],
                GamepadButton::RightTrigger => self.as_bytes()[6],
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
            (Stick::Left, [self.as_bytes()[1], self.as_bytes()[2]]),
            (Stick::Right, [self.as_bytes()[3], self.as_bytes()[4]]),
        ] {
            let [x, y] = position.map(decode_stick);
            raw.sticks.insert(id, StickInput { position: [x, -y] });
        }
        let mut touched = [false; 2];
        for side in self.contact_sides().into_iter().flatten() {
            touched[side] = true;
        }
        Input { raw, touched }
    }
}
