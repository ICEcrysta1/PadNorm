//! PlayStation 虚拟手柄的状态编码与灯光、震动反馈。

use padnorm_gamepad::GamepadButton;
use padnorm_gamepad::GamepadOutput;
use padnorm_gamepad::TouchpadSide;
use padnorm_gamepad::inputs::Sample;
use padnorm_gamepad::models::OutputKind;
use padnorm_plugin_api::Axis;
use padnorm_plugin_api::StickOutput;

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
            active: u8::from(!output.suppress_touch[TouchpadSide::half_at(x).index()]),
        })
    });
    // 触摸板纵向范围和陀螺仪倍率按协议传入，加速度均为每 g 8192。
    DeviceState {
        sticks: [lx, ly, rx, ry].map(|value| (i16::from(value) - 128) as i8),
        buttons: crate::encode_buttons(controls, output, mask),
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
        South => 0x000020,
        East => 0x000040,
        West => 0x000010,
        North => 0x000080,
        LeftShoulder => 0x000100,
        RightShoulder => 0x000200,
        LeftTrigger => 0x000400,
        RightTrigger => 0x000800,
        LeftStick => 0x004000,
        RightStick => 0x008000,
        Back => 0x001000,
        Start => 0x002000,
        Guide => 0x010000,
        Misc1 => 0x040000,
        Touchpad => 0x020000,
        LeftPaddle1 => 0x400000,
        RightPaddle1 => 0x800000,
        LeftPaddle2 => 0x100000,
        RightPaddle2 => 0x200000,
        _ => 0,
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

/// VIIPER 按值传递 DSOutputState，末尾保留两个完整的 DSTriggerEffect。
#[repr(C)]
pub(super) struct OutputState {
    pub(super) flags: [u8; 3],
    pub(super) small: u8,
    pub(super) large: u8,
    pub(super) color: [u8; 3],
    pub(super) player_leds: u8,
    pub(super) triggers: [[u8; 33]; 2],
}

pub(super) type Callback = unsafe extern "C" fn(usize, OutputState);
pub(super) type Ds4Callback = unsafe extern "C" fn(usize, u8, u8, u8, u8, u8, u8, u8, u8);

pub(super) unsafe extern "C" fn feedback(device: usize, output: OutputState) {
    let [first, second, third] = output.flags;
    // 普通震动和增强震动共用电机值，灯色有独立的更新标志。
    update_feedback(
        device,
        (first & 1 != 0 || third & 4 != 0).then_some([output.large, output.small]),
        (second & 4 != 0).then_some(output.color),
    );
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
    update_feedback(
        device,
        (flags & 1 != 0).then_some([large, small]),
        (flags & 2 != 0).then_some([red, green, blue]),
    );
}

fn update_feedback(device: usize, motors: Option<[u8; 2]>, color: Option<[u8; 3]>) {
    FeedbackTarget::update(device, |state| {
        state.motors = motors.unwrap_or(state.motors);
        state.color = color.or(state.color);
    });
}
