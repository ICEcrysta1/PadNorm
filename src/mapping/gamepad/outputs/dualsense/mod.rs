//! 映射和标准 SDL 采样到 VIIPER 的 DualSense 状态。

use super::quantize;
use crate::mapping::gamepad::Axis;
use crate::mapping::gamepad::GamepadButton;
use crate::mapping::gamepad::GamepadOutput;
use crate::mapping::gamepad::inputs::Sample;
use padnorm_plugin_api::StickOutput;

#[cfg(windows)]
mod native;
#[cfg(windows)]
pub(crate) use native::NativeDevice;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Contact {
    pub x: u16,
    pub y: u16,
    pub active: u8,
}

/// 与 VIIPER DSDeviceState 的字段和对齐一致。
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct DeviceState {
    pub sticks: [i8; 4],
    pub buttons: u32,
    pub dpad: u8,
    pub triggers: [u8; 2],
    pub contacts: [Contact; 2],
    pub gyro: [i16; 3],
    pub accel: [i16; 3],
}

impl DeviceState {
    pub(crate) fn from_mapped(
        controls: &[GamepadButton],
        output: &GamepadOutput,
        sample: &Sample,
    ) -> Self {
        use GamepadButton::*;

        let [up, down, left, right] =
            [DpadUp, DpadDown, DpadLeft, DpadRight].map(|button| output.button(button).pressed);
        let dpad = u8::from(up && !down)
            | (u8::from(down && !up) << 1)
            | (u8::from(left && !right) << 2)
            | (u8::from(right && !left) << 3);
        let [[lx, ly], [rx, ry]] =
            [Axis::LeftStick, Axis::RightStick].map(|axis| encode_position(output.stick(axis)));
        let contacts = sample.contacts.map(|contact| {
            contact.map_or_else(Contact::default, |[x, y]| Contact {
                x: (x.clamp(0.0, 1.0) * 1920.0).round() as u16,
                y: (y.clamp(0.0, 1.0) * 1070.0).round() as u16,
                active: u8::from(!output.suppress_touch[usize::from(x >= 0.5)]),
            })
        });
        // 对应 VIIPER 虚拟设备的标定报告：每度每秒 16.384、每 g 8192。
        Self {
            sticks: [lx, ly, rx, ry].map(|value| (i16::from(value) - 128) as i8),
            buttons: controls
                .iter()
                .copied()
                .filter(|&button| output.button(button).pressed)
                .fold(0, |bits, button| bits | mask(button)),
            dpad,
            triggers: [LeftTrigger, RightTrigger].map(|button| output.button(button).value),
            contacts,
            gyro: sample
                .gyro
                .map(|value| (value.to_degrees() * 16.384).round() as i16),
            accel: sample
                .accel
                .map(|value| (value * (8192.0 / 9.80665)).round() as i16),
        }
    }
}

pub(crate) fn mask(button: GamepadButton) -> u32 {
    use GamepadButton::*;
    match button {
        West => 0x000010,
        South => 0x000020,
        East => 0x000040,
        North => 0x000080,
        LeftShoulder => 0x000100,
        RightShoulder => 0x000200,
        LeftTrigger => 0x000400,
        RightTrigger => 0x000800,
        Select => 0x001000,
        Start => 0x002000,
        LeftStick => 0x004000,
        RightStick => 0x008000,
        Home => 0x010000,
        TouchpadClick => 0x020000,
        Microphone => 0x040000,
        LeftFunction => 0x100000,
        RightFunction => 0x200000,
        LeftPaddle => 0x400000,
        RightPaddle => 0x800000,
        DpadUp | DpadDown | DpadLeft | DpadRight => 0,
    }
}

pub(crate) fn decode_stick(value: u8) -> f64 {
    let signed = f64::from(value) - 128.0;
    signed / if value < 128 { 128.0 } else { 127.0 }
}

pub(crate) fn encode_position(output: StickOutput) -> [u8; 2] {
    quantize(
        output,
        |[x, y], inward| [x, -y].map(|value| encode_stick(value, inward)),
        |position| position.map(decode_stick),
    )
}

fn encode_stick(value: f64, inward: bool) -> u8 {
    let offset = value * if value < 0.0 { 128.0 } else { 127.0 };
    let offset = if inward {
        offset.trunc()
    } else {
        offset.round()
    };
    (128.0 + offset) as u8
}

#[cfg(test)]
#[path = "../../../../../tests/src/mapping/gamepad/outputs/dualsense/mod_test.rs"]
mod tests;
