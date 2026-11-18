//! XUSB 与 Xbox 360 虚拟输出共享的字段、按键位和摇杆精度。

use crate::mapping::GamepadButton;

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
