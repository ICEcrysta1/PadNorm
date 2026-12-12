//! PlayStation 虚拟手柄的状态编码与灯光、震动反馈。

use padnorm_gamepad::GamepadButton;
use padnorm_gamepad::GamepadOutput;
use padnorm_gamepad::inputs::Sample;
use padnorm_gamepad::models::OutputKind;
use padnorm_plugin_api::Axis;
use padnorm_plugin_api::StickOutput;

use crate::Feedback;
use crate::quantization::quantize;
use crate::server::FeedbackTarget;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Contact {
    pub x: u16,
    pub y: u16,
    pub active: u8,
}

/// 与 VIIPER DSDeviceState 的字段和对齐一致。
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeviceState {
    pub sticks: [i8; 4],
    pub buttons: u32,
    pub dpad: u8,
    pub triggers: [u8; 2],
    pub contacts: [Contact; 2],
    pub gyro: [i16; 3],
    pub accel: [i16; 3],
}

#[repr(C)]
#[derive(Default, PartialEq, Debug)]
pub(super) struct Ds4State {
    pub(super) sticks: [i8; 4],
    pub(super) buttons: u16,
    pub(super) dpad: u8,
    pub(super) triggers: [u8; 2],
    pub(super) contacts: [Contact; 2],
    pub(super) gyro: [i16; 3],
    pub(super) accel: [i16; 3],
}

impl Ds4State {
    pub(super) fn from_mapped(output: &GamepadOutput, sample: &Sample) -> Self {
        let state = encode(
            OutputKind::DualShock4.output_buttons(),
            output,
            sample,
            942.0,
            16.0,
        );
        // PS 和触摸板点击在 DS4 中占低两位，方向键仍通过独立字段传递。
        Self {
            sticks: state.sticks,
            buttons: state.buttons as u16 | ((state.buttons >> 16) & 3) as u16,
            dpad: state.dpad,
            triggers: state.triggers,
            contacts: state.contacts,
            gyro: state.gyro,
            accel: state.accel,
        }
    }
}

pub fn from_mapped(
    controls: &[GamepadButton],
    output: &GamepadOutput,
    sample: &Sample,
) -> DeviceState {
    encode(controls, output, sample, 1070.0, 16.384)
}

fn encode(
    controls: &[GamepadButton],
    output: &GamepadOutput,
    sample: &Sample,
    height: f32,
    gyro_scale: f32,
) -> DeviceState {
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
            y: (y.clamp(0.0, 1.0) * height).round() as u16,
            active: u8::from(!output.suppress_touch[usize::from(x >= 0.5)]),
        })
    });
    // 触摸板纵向范围和陀螺仪倍率按协议传入，加速度均为每 g 8192。
    DeviceState {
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
            .map(|value| (value.to_degrees() * gyro_scale).round() as i16),
        accel: sample
            .accel
            .map(|value| (value * (8192.0 / 9.80665)).round() as i16),
    }
}

fn mask(button: GamepadButton) -> u32 {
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

#[cfg(feature = "test-support")]
pub fn decode_stick(value: u8) -> f64 {
    let signed = f64::from(value) - 128.0;
    signed / if value < 128 { 128.0 } else { 127.0 }
}

pub fn encode_position(mut output: StickOutput) -> [u8; 2] {
    output.position[1] = -output.position[1];
    quantize::<8>(output).map(|offset| (128 + offset) as u8)
}

pub(super) type Callback = unsafe extern "C" fn(usize, u8, u8, u8, u8, u8, u8);
pub(super) type Ds4Callback = unsafe extern "C" fn(usize, u8, u8, u8, u8, u8, u8, u8, u8);

pub(super) unsafe extern "C" fn feedback(
    device: usize,
    small: u8,
    large: u8,
    red: u8,
    green: u8,
    blue: u8,
    _: u8,
) {
    let color = [red, green, blue];
    // VIIPER 的结构化反馈在报告未设置灯色时也返回零。
    FeedbackTarget::update(device, |state| {
        *state = Feedback {
            motors: [large, small],
            color: (color != [0; 3]).then_some(color),
        }
    });
}

pub(super) unsafe extern "C" fn ds4_feedback(
    device: usize,
    flags: u8,
    small: u8,
    large: u8,
    red: u8,
    green: u8,
    blue: u8,
    _: u8,
    _: u8,
) {
    FeedbackTarget::update(device, |state| {
        if flags & 1 != 0 {
            state.motors = [large, small];
        }
        if flags & 2 != 0 {
            state.color = Some([red, green, blue]);
        }
    });
}
