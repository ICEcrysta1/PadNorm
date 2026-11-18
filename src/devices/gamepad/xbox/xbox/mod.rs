//! Xbox 家族总控：统一输入状态与连接入口，具体传输由子模块负责。

use crate::{
    devices::gamepad::quantize,
    mapping::{GamepadButton, GamepadOutput, Input},
};
use padnorm_plugin_api::{ButtonState, InputState, Stick, StickInput, StickOutput};

#[cfg(windows)]
mod connect;
#[cfg(windows)]
pub(crate) use connect::{Passthrough, discover};

/// 保留 Xbox 原生的有符号 16 位摇杆及两路独立 8 位扳机。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct InputReport {
    pub(crate) buttons: u16,
    pub(crate) left_trigger: u8,
    pub(crate) right_trigger: u8,
    pub(crate) left_stick: [i16; 2],
    pub(crate) right_stick: [i16; 2],
}
pub(crate) const BUTTONS: &[GamepadButton] = GamepadButton::ALL
    .split_at(GamepadButton::Microphone.index())
    .0;
pub(crate) const TRIGGER_THRESHOLD: u8 = 30;

fn mask(button: GamepadButton) -> u16 {
    use GamepadButton::*;
    match button {
        DpadUp => 0x0001,
        DpadDown => 0x0002,
        DpadLeft => 0x0004,
        DpadRight => 0x0008,
        Start => 0x0010,
        Select => 0x0020,
        LeftStick => 0x0040,
        RightStick => 0x0080,
        LeftShoulder => 0x0100,
        RightShoulder => 0x0200,
        Home => 0x0400,
        South => 0x1000,
        East => 0x2000,
        West => 0x4000,
        North => 0x8000,
        _ => 0,
    }
}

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

    pub(crate) fn encode(&self, output: &GamepadOutput) -> Self {
        let buttons = BUTTONS
            .iter()
            .copied()
            .filter(|&button| output.button(button).pressed)
            .fold(self.buttons & 0x0800, |bits, button| bits | mask(button));
        let [left_stick, right_stick] = output.sticks.map(encode_position);
        Self {
            buttons,
            left_stick,
            right_stick,
            left_trigger: output.button(GamepadButton::LeftTrigger).value,
            right_trigger: output.button(GamepadButton::RightTrigger).value,
        }
    }
}

pub(crate) fn encode_position(output: StickOutput) -> [i16; 2] {
    quantize(
        output,
        |position, inward| position.map(|value| encode_i16(value, inward)),
        |position| position.map(decode_i16),
    )
}

pub(crate) fn decode_i16(value: i16) -> f64 {
    f64::from(value) / if value < 0 { 32768.0 } else { 32767.0 }
}

fn encode_i16(value: f64, inward: bool) -> i16 {
    let value = value * if value < 0.0 { 32768.0 } else { 32767.0 };
    if inward {
        value.trunc() as i16
    } else {
        value.round() as i16
    }
}

#[cfg(test)]
#[path = "../../../../../tests/src/devices/gamepad/xbox/xbox/mod_test.rs"]
mod tests;
