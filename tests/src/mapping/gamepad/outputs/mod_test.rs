//! 将测试内合成的协议帧和控件值组合成映射测试输入。

use super::xbox::OutputReport;
use super::xbox::decode_i16;
use super::xbox::mask;
use crate::mapping::gamepad::GamepadButton;
use crate::mapping::gamepad::Input;
use crate::mapping::gamepad::RawInput;
use crate::mapping::gamepad::device::models::DeviceKind;
use crate::mapping::gamepad::device::models::XBOX_TRIGGER_THRESHOLD;
use padnorm_plugin_api::ButtonState;
use padnorm_plugin_api::StickInput;

pub(crate) use crate::mapping::gamepad::inputs::dualsense as dualsense_input;

pub(crate) fn xbox_input(report: &OutputReport) -> Input {
    let mut raw = RawInput::default();
    for &button in DeviceKind::Xbox360.output_buttons() {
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
                pressed: value > XBOX_TRIGGER_THRESHOLD,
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
        touched: [false; 2],
    }
}
