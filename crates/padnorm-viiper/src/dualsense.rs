//! PlayStation 虚拟手柄的状态编码与灯光、震动反馈。

use padnorm_gamepad::GamepadButton;
use padnorm_gamepad::GamepadOutput;
use padnorm_gamepad::StickOutput;
use padnorm_gamepad::TouchpadId;
use padnorm_gamepad::models::OutputKind;
use padnorm_plugin_api::Axis;

use crate::quantization::quantize;
use crate::server::FeedbackTarget;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Contact {
    pub x: u16,
    pub y: u16,
    pub active: u8,
}

/// 与 VIIPER DSDeviceState 的字段和对齐一致。
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct DeviceState {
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

/// 虚拟槽随端点存在，按物理板和接触编号跟踪，移动和抬起其他手指不改变槽位。
#[derive(Clone, Copy, Default)]
pub(super) struct Encoder {
    slots: [Option<(TouchpadId, u32)>; 2],
    pub(super) pending_contacts: bool,
}

impl Encoder {
    // 换指时先释放旧槽，再将同一份采样中的新触点入队。每帧入队成功才推进槽位。
    pub(super) fn submit<T>(
        &mut self,
        encode: impl Fn(&mut Self) -> T,
        send: impl Fn(T) -> u8,
    ) -> u8 {
        let mut next = *self;
        loop {
            if send(encode(&mut next)) != 1 {
                return 0;
            }
            *self = next;
            if !self.pending_contacts {
                return 1;
            }
        }
    }

    pub(super) fn dualshock4(&mut self, output: &GamepadOutput) -> Ds4State {
        let state = self.encode(OutputKind::DualShock4.output_buttons(), output, 942.0, 16.0);
        // PS 和触摸板点击在 DS4 中占低两位，方向键仍通过独立字段传递。
        Ds4State {
            sticks: state.sticks,
            buttons: state.buttons as u16 | ((state.buttons >> 16) & 3) as u16,
            dpad: state.dpad,
            triggers: state.triggers,
            contacts: state.contacts,
            gyro: state.gyro,
            accel: state.accel,
        }
    }

    pub(super) fn dualsense(
        &mut self,
        controls: &[GamepadButton],
        output: &GamepadOutput,
    ) -> DeviceState {
        self.encode(controls, output, 1070.0, 16.384)
    }

    fn positions(&mut self, output: &GamepadOutput) -> [Option<[f32; 2]>; 2] {
        self.pending_contacts = false;
        let pads = &output.touchpads;
        if pads.first.is_none() || pads.second.is_none() {
            let pad = if pads.first.is_some() {
                TouchpadId::First
            } else {
                TouchpadId::Second
            };
            let contacts = pads[pad].unwrap_or_default();
            return std::array::from_fn(|i| {
                let key = contacts[i].map(|point| (pad, point.id));
                let slot = &mut self.slots[i];
                if slot.is_some() && key.is_some() && *slot != key {
                    *slot = None;
                    self.pending_contacts = true;
                    return None;
                }
                *slot = key;
                contacts[i].map(|point| [point.x, point.y])
            });
        }

        let contacts = TouchpadId::ALL.into_iter().flat_map(|pad| {
            pads[pad].iter().flatten().flatten().map(move |point| {
                (
                    (pad, point.id),
                    [(pad as usize as f32 + point.x) * 0.5, point.y],
                )
            })
        });
        let mut positions = self.slots.map(|slot| {
            let key = slot?;
            contacts
                .clone()
                .find(|&(id, _)| id == key)
                .map(|(_, xy)| xy)
        });
        // 同一连接内跨板递增编号，按接触先后填入空槽。保留仍在接触的手指及其位置。
        while positions.contains(&None) {
            let Some((key, xy)) = contacts
                .clone()
                .filter(|(key, _)| !self.slots.contains(&Some(*key)))
                .min_by(|((_, a), _), ((_, b), _)| (a.wrapping_sub(*b) as i32).cmp(&0))
            else {
                break;
            };
            // VIIPER 的触点槽只有坐标和按下状态。换指先报告抬起，再补位。
            let Some(free) = self.slots.iter().position(Option::is_none) else {
                self.pending_contacts = true;
                break;
            };
            let preferred = key.0 as usize;
            let index = if self.slots[preferred].is_none() {
                preferred
            } else {
                free
            };
            self.slots[index] = Some(key);
            positions[index] = Some(xy);
        }
        for (slot, position) in self.slots.iter_mut().zip(positions) {
            if position.is_none() {
                *slot = None;
            }
        }
        positions
    }

    fn encode(
        &mut self,
        controls: &[GamepadButton],
        output: &GamepadOutput,
        height: f32,
        gyro_scale: f32,
    ) -> DeviceState {
        use GamepadButton::*;

        let [up, down, left, right] =
            [DpadUp, DpadDown, DpadLeft, DpadRight].map(|button| output.button(button).pressed);
        let dpad =
            u8::from(up) | (u8::from(down) << 1) | (u8::from(left) << 2) | (u8::from(right) << 3);
        let [[lx, ly], [rx, ry]] =
            [Axis::LeftStick, Axis::RightStick].map(|axis| encode_position(output.stick(axis)));
        let contacts = self.positions(output).map(|contact| {
            contact.map_or_else(Contact::default, |[x, y]| Contact {
                x: (x.clamp(0.0, 1.0) * 1920.0).round() as u16,
                y: (y.clamp(0.0, 1.0) * height).round() as u16,
                active: 1,
            })
        });
        // 触摸板纵向范围和陀螺仪倍率按协议传入，加速度均为每 g 8192。
        DeviceState {
            sticks: [lx, ly, rx, ry].map(|value| (i16::from(value) - 128) as i8),
            buttons: crate::encode_buttons(controls, output, mask),
            dpad,
            triggers: [LeftTrigger, RightTrigger].map(|button| output.button(button).value),
            contacts,
            gyro: output
                .gyro
                .map(|value| (value.to_degrees() * gyro_scale).round() as i16),
            accel: output
                .accel
                .map(|value| (value * (8192.0 / 9.80665)).round() as i16),
        }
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

fn encode_position(mut output: StickOutput) -> [u8; 2] {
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
    FeedbackTarget::update(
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
    FeedbackTarget::update(
        device,
        (flags & 1 != 0).then_some([large, small]),
        (flags & 2 != 0).then_some([red, green, blue]),
    );
}
