//! DualSense 原始 USB 报告布局及抽象输入转换。

use std::io;

use super::super::GamepadButton;
#[cfg(any(windows, test))]
use super::super::Input;
#[cfg(any(windows, test))]
use super::super::RawInput;
#[cfg(any(windows, test))]
use padnorm_plugin_api::ButtonState;
#[cfg(any(windows, test))]
use padnorm_plugin_api::StickInput;

const CONTACT_OFFSETS: [usize; 2] = [33, 37];

#[derive(Debug)]
pub(crate) struct ReportError;

impl std::error::Error for ReportError {}

/// DualSense 和 Edge 的完整 USB 输入报告，包含报告 ID。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Report([u8; 64]);

impl Report {
    /// 仅接收 USB 扩展报告；蓝牙报文不能按 USB 布局解释。
    pub(crate) fn from_bytes(bytes: [u8; 64]) -> io::Result<Self> {
        if bytes[0] != 0x01 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, ReportError));
        }
        Ok(Self(bytes))
    }

    /// 完整 64 字节；未参与映射的字段保持原始值。
    pub(crate) fn as_bytes(&self) -> &[u8; 64] {
        &self.0
    }

    /// 仅供报告字段所属模块及映射处理使用，不重新生成时间戳和触点信息。
    #[cfg(test)]
    pub(crate) fn as_bytes_mut(&mut self) -> &mut [u8; 64] {
        &mut self.0
    }
    pub(crate) fn pressed(&self, button: GamepadButton) -> bool {
        use GamepadButton::*;
        let hat = self.0[8] & 0x0f;
        match button {
            DpadUp => matches!(hat, 0 | 1 | 7),
            DpadRight => matches!(hat, 1..=3),
            DpadDown => matches!(hat, 3..=5),
            DpadLeft => matches!(hat, 5..=7),
            _ => {
                let (offset, mask) = button_field(button);
                self.0[offset] & mask != 0
            }
        }
    }

    pub(crate) fn set_button(&mut self, button: GamepadButton, pressed: bool) {
        let (offset, mask) = button_field(button);
        self.0[offset] = (self.0[offset] & !mask) | if pressed { mask } else { 0 };
    }

    /// 两个独立的硬件触点。报告原样保存，仅提取有效触点所在的半区。
    pub(crate) fn contact_sides(&self) -> [Option<usize>; 2] {
        CONTACT_OFFSETS.map(|offset| {
            let x = u16::from(self.0[offset + 1]) | (u16::from(self.0[offset + 2] & 0x0f) << 8);
            (self.0[offset] & 0x80 == 0).then_some(usize::from(x >= 960))
        })
    }

    /// 一次写入四个方向；相反方向抵消，垂直和水平两个轴独立处理。
    pub(crate) fn set_dpad(&mut self, [up, right, down, left]: [bool; 4]) {
        let vertical = i8::from(down) - i8::from(up);
        let horizontal = i8::from(right) - i8::from(left);
        let hat = match (horizontal, vertical) {
            (0, -1) => 0,
            (1, -1) => 1,
            (1, 0) => 2,
            (1, 1) => 3,
            (0, 1) => 4,
            (-1, 1) => 5,
            (-1, 0) => 6,
            (-1, -1) => 7,
            _ => 8,
        };
        self.0[8] = (self.0[8] & 0xf0) | hat;
    }

    pub(crate) fn set_axes(&mut self, left: [u8; 2], right: [u8; 2], triggers: [u8; 2]) {
        self.0[1..7].copy_from_slice(&[
            left[0],
            left[1],
            right[0],
            right[1],
            triggers[0],
            triggers[1],
        ]);
    }

    pub(crate) fn suppress_contacts(&mut self, suppress: [bool; 2]) {
        for (offset, side) in CONTACT_OFFSETS.into_iter().zip(self.contact_sides()) {
            if side.is_some_and(|side| suppress[side]) {
                self.0[offset] |= 0x80;
            }
        }
    }
}

fn button_field(button: GamepadButton) -> (usize, u8) {
    use GamepadButton::*;
    match button {
        South => (8, 0x20),
        East => (8, 0x40),
        West => (8, 0x10),
        North => (8, 0x80),
        LeftShoulder => (9, 0x01),
        RightShoulder => (9, 0x02),
        LeftTrigger => (9, 0x04),
        RightTrigger => (9, 0x08),
        LeftStick => (9, 0x40),
        RightStick => (9, 0x80),
        Select => (9, 0x10),
        Start => (9, 0x20),
        Home => (10, 0x01),
        Microphone => (10, 0x04),
        TouchpadClick => (10, 0x02),
        LeftFunction => (10, 0x10),
        RightFunction => (10, 0x20),
        LeftPaddle => (10, 0x40),
        RightPaddle => (10, 0x80),
        DpadUp | DpadRight | DpadDown | DpadLeft => unreachable!("十字键共用一个 hat 字段"),
    }
}

pub(crate) fn decode_stick(value: u8) -> f64 {
    let signed = f64::from(value) - 128.0;
    signed / if value < 128 { 128.0 } else { 127.0 }
}

#[cfg(any(windows, test))]
pub(crate) fn dualsense(report: &Report, controls: &[GamepadButton]) -> Input {
    let mut raw = RawInput::default();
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
        raw.set_control(button, ButtonState { pressed, value });
    }
    for (axis, offset) in [
        (super::super::Axis::LeftStick, 1),
        (super::super::Axis::RightStick, 3),
    ] {
        let x = decode_stick(report.as_bytes()[offset]);
        let y = decode_stick(report.as_bytes()[offset + 1]);
        raw.set_control(
            axis,
            super::super::AxisInput::Stick(StickInput { position: [x, -y] }),
        );
    }
    let mut touched = [false; 2];
    for side in report.contact_sides().into_iter().flatten() {
        touched[side] = true;
    }
    Input { raw, touched }
}
