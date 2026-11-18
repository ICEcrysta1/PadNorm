//! DualSense共用输入状态，兼容64字节USB布局，不重建序号、时间戳或触点ID。

use super::super::dualsense_edge::buttons::edge;
use super::{buttons, left_stick, right_stick, touchpad};
use crate::{
    devices::gamepad::quantize,
    mapping::{GamepadButton, GamepadOutput, Input},
};
use padnorm_plugin_api::{ButtonState, InputState, Stick, StickInput, StickOutput};
use std::io;

/// DualSense 和 Edge 的完整 USB 输入报告，包含报告 ID。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InputReport([u8; 64]);

impl InputReport {
    /// 仅接收 USB 扩展报告；蓝牙报文不能按 USB 布局解释。
    pub fn from_bytes(bytes: [u8; 64]) -> io::Result<Self> {
        if bytes[0] != 0x01 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                i18n!(err_device_dualsense_report),
            ));
        }
        Ok(Self(bytes))
    }

    /// 完整 64 字节；未参与映射的字段保持原始值。
    pub fn as_bytes(&self) -> &[u8; 64] {
        &self.0
    }

    /// 仅供报告字段所属模块及映射处理使用，不重新生成时间戳和触点信息。
    pub(crate) fn as_bytes_mut(&mut self) -> &mut [u8; 64] {
        &mut self.0
    }
    pub(crate) fn decode(&self, controls: &[GamepadButton]) -> Input {
        let mut raw = InputState::default();
        for &button in controls {
            let pressed = self.pressed(button);
            let value = match button {
                GamepadButton::LeftTrigger => buttons::shoulder::l2::value(self),
                GamepadButton::RightTrigger => buttons::shoulder::r2::value(self),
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
            (Stick::Left, left_stick::position(self)),
            (Stick::Right, right_stick::position(self)),
        ] {
            let [x, y] = position.map(decode_stick);
            raw.sticks.insert(id, StickInput { position: [x, -y] });
        }
        let mut touched = [false; 2];
        for contact in touchpad::contacts(self) {
            if contact.active {
                touched[usize::from(contact.x >= 960)] = true;
            }
        }
        Input { raw, touched }
    }

    fn pressed(&self, button: GamepadButton) -> bool {
        use GamepadButton::*;
        match button {
            South => buttons::face::cross::pressed(self),
            East => buttons::face::circle::pressed(self),
            West => buttons::face::square::pressed(self),
            North => buttons::face::triangle::pressed(self),
            DpadUp => buttons::dpad::up::pressed(self),
            DpadRight => buttons::dpad::right::pressed(self),
            DpadDown => buttons::dpad::down::pressed(self),
            DpadLeft => buttons::dpad::left::pressed(self),
            LeftShoulder => buttons::shoulder::l1::pressed(self),
            RightShoulder => buttons::shoulder::r1::pressed(self),
            LeftTrigger => buttons::shoulder::l2::pressed(self),
            RightTrigger => buttons::shoulder::r2::pressed(self),
            LeftStick => buttons::stick::l3::pressed(self),
            RightStick => buttons::stick::r3::pressed(self),
            Select => buttons::system::create::pressed(self),
            Start => buttons::system::options::pressed(self),
            Home => buttons::system::ps::pressed(self),
            Microphone => buttons::system::microphone::pressed(self),
            TouchpadClick => buttons::system::touchpad_click::pressed(self),
            LeftFunction => edge::left_fn::pressed(self),
            RightFunction => edge::right_fn::pressed(self),
            LeftPaddle => edge::left_back::pressed(self),
            RightPaddle => edge::right_back::pressed(self),
        }
    }

    pub(crate) fn encode(&self, controls: &[GamepadButton], output: &GamepadOutput) -> Self {
        use GamepadButton::*;
        let mut report = *self;
        for &button in controls {
            let pressed = output.button(button).pressed;
            match button {
                DpadUp | DpadRight | DpadDown | DpadLeft => {}
                South => buttons::face::cross::set(&mut report, pressed),
                East => buttons::face::circle::set(&mut report, pressed),
                West => buttons::face::square::set(&mut report, pressed),
                North => buttons::face::triangle::set(&mut report, pressed),
                LeftShoulder => buttons::shoulder::l1::set(&mut report, pressed),
                RightShoulder => buttons::shoulder::r1::set(&mut report, pressed),
                LeftTrigger => buttons::shoulder::l2::set(&mut report, pressed),
                RightTrigger => buttons::shoulder::r2::set(&mut report, pressed),
                LeftStick => buttons::stick::l3::set(&mut report, pressed),
                RightStick => buttons::stick::r3::set(&mut report, pressed),
                Select => buttons::system::create::set(&mut report, pressed),
                Start => buttons::system::options::set(&mut report, pressed),
                Home => buttons::system::ps::set(&mut report, pressed),
                Microphone => buttons::system::microphone::set(&mut report, pressed),
                TouchpadClick => buttons::system::touchpad_click::set(&mut report, pressed),
                LeftFunction => edge::left_fn::set(&mut report, pressed),
                RightFunction => edge::right_fn::set(&mut report, pressed),
                LeftPaddle => edge::left_back::set(&mut report, pressed),
                RightPaddle => edge::right_back::set(&mut report, pressed),
            }
        }
        let directions = [DpadUp, DpadRight, DpadDown, DpadLeft];
        let mapped = directions.map(|button| output.button(button).pressed);
        if mapped != directions.map(|button| self.pressed(button)) {
            buttons::dpad::set(&mut report, mapped);
        }
        buttons::shoulder::l2::set_value(&mut report, output.button(LeftTrigger).value);
        buttons::shoulder::r2::set_value(&mut report, output.button(RightTrigger).value);
        let [left, right] = output.sticks.map(encode_position);
        report.0[1..5].copy_from_slice(&[left[0], left[1], right[0], right[1]]);
        for (index, contact) in touchpad::contacts(self).into_iter().enumerate() {
            if contact.active && output.suppress_touch[usize::from(contact.x >= 960)] {
                report.0[33 + index * 4] |= 0x80;
            }
        }
        report
    }
}

pub(crate) fn encode_position(output: StickOutput) -> [u8; 2] {
    quantize(
        output,
        |[x, y], inward| [x, -y].map(|value| encode_stick(value, inward)),
        |position| position.map(decode_stick),
    )
}

pub(crate) fn decode_stick(value: u8) -> f64 {
    let signed = f64::from(value) - 128.0;
    signed / if value < 128 { 128.0 } else { 127.0 }
}

fn encode_stick(value: f64, inward: bool) -> u8 {
    let offset = value * if value < 0.0 { 128.0 } else { 127.0 };
    // 需要收回圆内的坐标向中心量化，其余坐标保持最近整数舍入。
    let offset = if inward {
        offset.trunc()
    } else {
        offset.round()
    };
    (128.0 + offset) as u8
}

#[cfg(test)]
#[path = "../../../../../tests/src/devices/gamepad/sony/dualsense/report_test.rs"]
mod tests;
