//! Switch 2 Pro 的 12 位摇杆、数字扳机、体感和震动反馈。

use padnorm_gamepad::GamepadButton;
use padnorm_gamepad::GamepadOutput;
use padnorm_gamepad::inputs::Sample;
use padnorm_gamepad::models::OutputKind;
use padnorm_plugin_api::Axis;
use padnorm_plugin_api::StickOutput;

use crate::quantization::quantize;
use crate::server::FeedbackTarget;

#[repr(C)]
#[derive(Debug, PartialEq)]
pub(super) struct DeviceState {
    pub(super) buttons: u32,
    pub(super) sticks: [[u16; 2]; 2],
    pub(super) accel: [i16; 3],
    pub(super) gyro: [i16; 3],
}

impl DeviceState {
    pub(super) fn from_mapped(output: &GamepadOutput, sample: &Sample) -> Self {
        use GamepadButton::*;
        let buttons = OutputKind::Switch2Pro
            .output_buttons()
            .iter()
            .copied()
            .filter(|&button| output.button(button).pressed)
            .fold(0, |bits, button| {
                bits | match button {
                    South => 0x01,
                    East => 0x02,
                    West => 0x04,
                    North => 0x08,
                    RightShoulder => 0x10,
                    RightTrigger => 0x20,
                    Start => 0x40,
                    RightStick => 0x80,
                    DpadDown => 0x100,
                    DpadRight => 0x200,
                    DpadLeft => 0x400,
                    DpadUp => 0x800,
                    LeftShoulder => 0x1000,
                    LeftTrigger => 0x2000,
                    Select => 0x4000,
                    LeftStick => 0x8000,
                    Home => 0x10000,
                    RightPaddle => 0x40000,
                    LeftPaddle => 0x80000,
                    _ => 0,
                }
            });
        // VIIPER 的原始 IMU 坐标按 X、-Z、Y 排列，量程分别为 8g 和 34.8 rad/s。
        let motion = |[x, y, z]: [f32; 3], range: f32| {
            [x, -z, y].map(|value| (value * f32::from(i16::MAX) / range).round() as i16)
        };
        Self {
            buttons,
            sticks: [Axis::LeftStick, Axis::RightStick]
                .map(|axis| encode_position(output.stick(axis))),
            accel: motion(sample.accel, 8.0 * 9.80665),
            gyro: motion(sample.gyro, 34.8),
        }
    }
}

fn encode_position(output: StickOutput) -> [u16; 2] {
    quantize::<12>(output).map(|offset| (2048 + offset) as u16)
}

#[repr(C)]
#[derive(Default)]
pub(super) struct OutputState {
    pub(super) left: [u8; 16],
    pub(super) right: [u8; 16],
    pub(super) flags: u8,
    pub(super) leds: u8,
}

pub(super) type Callback = unsafe extern "C" fn(usize, OutputState);

pub(super) unsafe extern "C" fn feedback(device: usize, output: OutputState) {
    if output.flags & 1 == 0 {
        return;
    }
    // SDL 的双频 HD 震动数据分别携带低频和高频振幅，取两侧各频段最大值送到双电机。
    let mut motors = [0; 2];
    for data in [output.left, output.right] {
        if data[0] >> 4 == 5 {
            motors[0] = motors[0].max(data[5]);
            motors[1] = motors[1].max((data[3] << 4) | (data[2] >> 4));
        }
    }
    FeedbackTarget::update(device, |state| state.motors = motors);
}
