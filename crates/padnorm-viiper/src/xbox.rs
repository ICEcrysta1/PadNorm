//! Xbox 360 按键位、摇杆量化、扳机行程与双电机反馈。

use padnorm_gamepad::GamepadButton;
use padnorm_gamepad::GamepadOutput;
use padnorm_gamepad::models::OutputKind;
use padnorm_plugin_api::Axis;
use padnorm_plugin_api::StickOutput;

use crate::Feedback;
use crate::quantization::quantize;
use crate::server::FeedbackTarget;

pub(super) type Callback = unsafe extern "C" fn(usize, u8, u8);

/// ABI 布局对应 third_party/viiper/libVIIPER.h 的 Xbox360DeviceState。
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct OutputReport {
    pub buttons: u32,
    pub left_trigger: u8,
    pub right_trigger: u8,
    pub left_stick: [i16; 2],
    pub right_stick: [i16; 2],
    pub reserved: [u8; 6],
}

fn mask(button: GamepadButton) -> u32 {
    use GamepadButton::*;
    match button {
        South => 0x1000,
        East => 0x2000,
        West => 0x4000,
        North => 0x8000,
        DpadUp => 0x0001,
        DpadRight => 0x0008,
        DpadDown => 0x0002,
        DpadLeft => 0x0004,
        LeftShoulder => 0x0100,
        RightShoulder => 0x0200,
        LeftStick => 0x0040,
        RightStick => 0x0080,
        Back => 0x0020,
        Start => 0x0010,
        Guide => 0x0400,
        _ => 0,
    }
}

impl OutputReport {
    pub(super) fn from_mapped(output: &GamepadOutput) -> Self {
        let [left_stick, right_stick] =
            [Axis::LeftStick, Axis::RightStick].map(|axis| encode_position(output.stick(axis)));
        Self {
            buttons: crate::encode_buttons(OutputKind::Xbox360.output_buttons(), output, mask),
            reserved: [0; 6],
            left_stick,
            right_stick,
            left_trigger: output.button(GamepadButton::LeftTrigger).value,
            right_trigger: output.button(GamepadButton::RightTrigger).value,
        }
    }
}

fn encode_position(output: StickOutput) -> [i16; 2] {
    quantize::<16>(output).map(|value| value as i16)
}

pub(super) unsafe extern "C" fn rumble(handle: usize, left: u8, right: u8) {
    FeedbackTarget::update(handle, |state| {
        *state = Feedback {
            motors: [left, right],
            color: None,
        }
    });
}
