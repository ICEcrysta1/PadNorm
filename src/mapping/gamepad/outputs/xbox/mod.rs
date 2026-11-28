//! 抽象状态到 Xbox 360 按键位、轴量化和原生提交。

use super::quantize;
use crate::mapping::gamepad::Axis;
use crate::mapping::gamepad::GamepadButton;
use crate::mapping::gamepad::GamepadOutput;
use crate::mapping::gamepad::device::models::DeviceKind;
use padnorm_plugin_api::StickOutput;

#[cfg(windows)]
mod native;
#[cfg(windows)]
pub(crate) use native::NativeDevice;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct OutputReport {
    pub(crate) buttons: u16,
    pub(crate) left_trigger: u8,
    pub(crate) right_trigger: u8,
    pub(crate) left_stick: [i16; 2],
    pub(crate) right_stick: [i16; 2],
}
pub(crate) fn mask(button: GamepadButton) -> u16 {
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

pub(crate) fn decode_i16(value: i16) -> f64 {
    f64::from(value) / if value < 0 { 32768.0 } else { 32767.0 }
}

impl OutputReport {
    pub(crate) fn from_mapped(output: &GamepadOutput) -> Self {
        let buttons = DeviceKind::Xbox360
            .output_buttons()
            .iter()
            .copied()
            .filter(|&button| output.button(button).pressed)
            .fold(0, |bits, button| bits | mask(button));
        let [left_stick, right_stick] =
            [Axis::LeftStick, Axis::RightStick].map(|axis| encode_position(output.stick(axis)));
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
