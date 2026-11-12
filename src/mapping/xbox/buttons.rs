//! Xbox按键身份、协议位掩码与原始按下状态。

use serde::{Deserialize, Serialize};

use crate::{devices::gamepad::xbox::InputReport, mapping::GamepadButton};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(usize)]
pub(crate) enum Button {
    A,
    B,
    X,
    Y,
    DpadUp,
    DpadRight,
    DpadDown,
    DpadLeft,
    Lb,
    Rb,
    Lt,
    Rt,
    LeftStick,
    RightStick,
    Back,
    Start,
    Guide,
}

impl Button {
    pub(crate) fn control(self) -> padnorm_plugin_api::Control {
        use padnorm_plugin_api::{Button as Abstract, Control, Trigger};
        Control::Button(match self {
            Self::A => Abstract::South,
            Self::B => Abstract::East,
            Self::X => Abstract::West,
            Self::Y => Abstract::North,
            Self::DpadUp => Abstract::DpadUp,
            Self::DpadRight => Abstract::DpadRight,
            Self::DpadDown => Abstract::DpadDown,
            Self::DpadLeft => Abstract::DpadLeft,
            Self::Lb => Abstract::LeftShoulder,
            Self::Rb => Abstract::RightShoulder,
            Self::Lt => return Control::Trigger(Trigger::Left),
            Self::Rt => return Control::Trigger(Trigger::Right),
            Self::LeftStick => Abstract::LeftStick,
            Self::RightStick => Abstract::RightStick,
            Self::Back => Abstract::Select,
            Self::Start => Abstract::Start,
            Self::Guide => Abstract::Home,
        })
    }

    pub(crate) const COUNT: usize = 17;
    pub(crate) const TRIGGER_THRESHOLD: u8 = 30;
    pub(crate) const ALL: [Self; Self::COUNT] = [
        Self::A,
        Self::B,
        Self::X,
        Self::Y,
        Self::DpadUp,
        Self::DpadRight,
        Self::DpadDown,
        Self::DpadLeft,
        Self::Lb,
        Self::Rb,
        Self::Lt,
        Self::Rt,
        Self::LeftStick,
        Self::RightStick,
        Self::Back,
        Self::Start,
        Self::Guide,
    ];

    pub(crate) const fn index(self) -> usize {
        self as usize
    }

    pub(super) fn mask(self) -> u16 {
        match self {
            Self::DpadUp => 0x0001,
            Self::DpadDown => 0x0002,
            Self::DpadLeft => 0x0004,
            Self::DpadRight => 0x0008,
            Self::Start => 0x0010,
            Self::Back => 0x0020,
            Self::LeftStick => 0x0040,
            Self::RightStick => 0x0080,
            Self::Lb => 0x0100,
            Self::Rb => 0x0200,
            Self::Guide => 0x0400,
            Self::A => 0x1000,
            Self::B => 0x2000,
            Self::X => 0x4000,
            Self::Y => 0x8000,
            Self::Lt | Self::Rt => 0,
        }
    }

    pub(super) fn trigger_index(self) -> Option<usize> {
        GamepadButton::Xbox(self).trigger_index()
    }

    pub(super) fn pressed(self, input: &InputReport) -> bool {
        match self {
            Self::Lt => input.left_trigger > Self::TRIGGER_THRESHOLD,
            Self::Rt => input.right_trigger > Self::TRIGGER_THRESHOLD,
            _ => input.buttons & self.mask() != 0,
        }
    }
}

impl crate::plugins::InputAdapter for InputReport {
    fn plugin_input(&self, device_id: &str) -> std::io::Result<padnorm_plugin_api::InputState> {
        use padnorm_plugin_api::{ButtonState, Control, InputState, Stick, StickInput};

        use crate::mapping::{GamepadButton, axes::decode_i16};

        let device = crate::plugins::device(device_id)?;
        if !device.is_xbox() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                i18n!(err_mapping_xbox_protocol),
            ));
        }
        let mut input = InputState::default();
        let triggers = [self.left_trigger, self.right_trigger];
        for source in device.buttons {
            let GamepadButton::Xbox(button) = source else {
                unreachable!("Xbox 型号只声明本协议按键");
            };
            let pressed = button.pressed(self);
            let state = ButtonState {
                pressed,
                value: button
                    .trigger_index()
                    .map_or(if pressed { 255 } else { 0 }, |index| triggers[index]),
            };
            match button.control() {
                Control::Button(id) => {
                    input.buttons.insert(id, state);
                }
                Control::Trigger(id) => {
                    input.triggers.insert(id, state);
                }
                Control::Stick(_) => unreachable!("物理按键不能声明为摇杆"),
            }
        }
        for (id, position) in [
            (Stick::Left, self.left_stick),
            (Stick::Right, self.right_stick),
        ] {
            input.sticks.insert(
                id,
                StickInput {
                    position: position.map(decode_i16),
                },
            );
        }
        Ok(input)
    }
}
