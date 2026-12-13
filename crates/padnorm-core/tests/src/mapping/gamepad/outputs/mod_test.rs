//! 将测试内合成的协议帧和控件值组合成映射测试输入。

use padnorm_gamepad::decode_i16;
use padnorm_gamepad::inputs::Input;
use padnorm_gamepad::inputs::RawInput;
use padnorm_gamepad::models::DEFAULT_TRIGGER_THRESHOLD;
use padnorm_gamepad::models::OutputKind;
use padnorm_plugin_api::ButtonState;
use padnorm_plugin_api::StickInput;
use padnorm_viiper::test_support::OutputReport;
use padnorm_viiper::test_support::decode_stick;
use padnorm_viiper::test_support::from_mapped;
use padnorm_viiper::test_support::mask;

use crate::mapping::gamepad::GamepadButton;

pub(crate) fn xbox_input(report: &OutputReport) -> Input {
    let mut raw = RawInput::default();
    for &button in OutputKind::Xbox360.output_buttons() {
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
        raw.set_control(
            button,
            ButtonState {
                pressed: value > DEFAULT_TRIGGER_THRESHOLD,
                value,
            },
        );
    }
    use crate::mapping::gamepad::Axis;
    use crate::mapping::gamepad::AxisInput;
    for (axis, position) in [
        (Axis::LeftStick, report.left_stick),
        (Axis::RightStick, report.right_stick),
    ] {
        raw.set_control(
            axis,
            AxisInput::Stick(StickInput {
                position: position.map(decode_i16),
            }),
        );
    }
    Input {
        raw,
        ..Default::default()
    }
}

// 用于构造映射测试输入的旧报告样例，实体采集统一由 SDL Gamepad 完成。
const CONTACT_OFFSETS: [usize; 2] = [33, 37];

/// DualSense 和 Edge 的完整 USB 输入报告，包含报告 ID。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct DualSenseReport([u8; 64]);

impl DualSenseReport {
    pub(crate) fn from_bytes(bytes: [u8; 64]) -> Option<Self> {
        (bytes[0] == 1).then_some(Self(bytes))
    }

    pub(crate) fn as_bytes(&self) -> &[u8; 64] {
        &self.0
    }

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

    fn contacts(&self) -> [Option<[f32; 2]>; 2] {
        CONTACT_OFFSETS.map(|offset| {
            let bytes = &self.0;
            let x = u16::from(bytes[offset + 1]) | (u16::from(bytes[offset + 2] & 15) << 8);
            let y = (u16::from(bytes[offset + 2]) >> 4) | (u16::from(bytes[offset + 3]) << 4);
            (bytes[offset] & 0x80 == 0).then_some([f32::from(x) / 1920.0, f32::from(y) / 1070.0])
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
        Back => (9, 0x10),
        Start => (9, 0x20),
        Guide => (10, 0x01),
        Misc1 => (10, 0x04),
        Misc2 | Misc3 | Misc4 | Misc5 | Misc6 => unreachable!("DualSense 只支持第一个扩展键"),
        Touchpad => (10, 0x02),
        LeftPaddle1 => (10, 0x40),
        RightPaddle1 => (10, 0x80),
        LeftPaddle2 => (10, 0x10),
        RightPaddle2 => (10, 0x20),
        DpadUp | DpadRight | DpadDown | DpadLeft => unreachable!("十字键共用一个 hat 字段"),
    }
}

pub(crate) fn dualsense_input(
    report: &DualSenseReport,
    controls: &[GamepadButton],
    touchpad: &mut padnorm_gamepad::inputs::Touchpad,
) -> Input {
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
        (crate::mapping::gamepad::Axis::LeftStick, 1),
        (crate::mapping::gamepad::Axis::RightStick, 3),
    ] {
        let x = decode_stick(report.as_bytes()[offset]);
        let y = decode_stick(report.as_bytes()[offset + 1]);
        raw.set_control(
            axis,
            crate::mapping::gamepad::AxisInput::Stick(StickInput { position: [x, -y] }),
        );
    }
    touchpad.update(report.contacts().into_iter().flatten());
    Input {
        raw,
        touchpad: *touchpad,
    }
}

pub(crate) fn encode_dualsense(
    source: &DualSenseReport,
    controls: &[GamepadButton],
    output: &crate::mapping::gamepad::GamepadOutput,
) -> DualSenseReport {
    let state = from_mapped(
        controls,
        output,
        &padnorm_gamepad::inputs::Sample {
            contacts: source.contacts(),
            ..Default::default()
        },
    );
    let mut report = *source;
    report.0[1..5].copy_from_slice(&state.sticks.map(|value| (i16::from(value) + 128) as u8));
    report.0[5..7].copy_from_slice(&state.triggers);
    let [b0, b1, b2, _] = state.buttons.to_le_bytes();
    report.0[8] = b0;
    report.0[9] = b1;
    report.0[10] = (report.0[10] & !0xf7) | b2;
    report.set_dpad(std::array::from_fn(|index| {
        state.dpad & [1, 8, 2, 4][index] != 0
    }));
    for (offset, contact) in CONTACT_OFFSETS.into_iter().zip(state.contacts) {
        if contact.active == 0 {
            report.0[offset] |= 0x80;
        }
    }
    report
}

#[test]
fn neutral_output_releases_both_protocols() {
    let output = crate::mapping::gamepad::GamepadOutput::default();
    let sample = padnorm_gamepad::inputs::Sample::default();
    assert_eq!(OutputReport::from_mapped(&output), OutputReport::default());
    assert_eq!(
        from_mapped(OutputKind::DualSenseEdge.output_buttons(), &output, &sample),
        padnorm_viiper::test_support::DeviceState::default()
    );
}

#[path = "dualsense/encoding_test.rs"]
mod dualsense;
#[path = "xbox/encoding_test.rs"]
mod xbox;
