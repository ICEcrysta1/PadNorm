//! 抽象状态到 Xbox 360 按键位、轴量化和原生提交。

use super::quantize;
use crate::mapping::gamepad::{
    GamepadButton, GamepadOutput,
    reports::xbox::{BUTTONS, InputReport, decode_i16, mask},
};
use padnorm_plugin_api::StickOutput;

#[cfg(windows)]
mod native;
#[cfg(windows)]
pub(crate) use native::NativeDevice;

impl InputReport {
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

fn encode_i16(value: f64, inward: bool) -> i16 {
    let value = value * if value < 0.0 { 32768.0 } else { 32767.0 };
    if inward {
        value.trunc() as i16
    } else {
        value.round() as i16
    }
}

#[cfg(test)]
#[path = "../../../../../tests/src/mapping/gamepad/outputs/xbox/mod_test.rs"]
mod tests;
