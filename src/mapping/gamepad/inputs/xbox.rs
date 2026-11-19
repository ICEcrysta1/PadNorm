//! 将 Xbox 原始状态解码为统一输入。

use crate::mapping::gamepad::{
    GamepadButton, Input,
    reports::xbox::{BUTTONS, InputReport, decode_i16, mask},
};
use padnorm_plugin_api::{ButtonState, InputState, Stick, StickInput};

pub(crate) const TRIGGER_THRESHOLD: u8 = 30;

impl InputReport {
    pub(crate) fn decode(&self) -> Input {
        let mut raw = InputState::default();
        for &button in BUTTONS {
            let value = match button {
                GamepadButton::LeftTrigger => self.left_trigger,
                GamepadButton::RightTrigger => self.right_trigger,
                _ => {
                    if self.buttons & mask(button) != 0 {
                        255
                    } else {
                        0
                    }
                }
            };
            button.insert(
                &mut raw,
                ButtonState {
                    pressed: value > TRIGGER_THRESHOLD,
                    value,
                },
            );
        }
        for (id, position) in [
            (Stick::Left, self.left_stick),
            (Stick::Right, self.right_stick),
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
}
