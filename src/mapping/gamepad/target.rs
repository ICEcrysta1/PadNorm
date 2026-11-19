//! 抽象按键身份与绑定目标。

use std::io;

use padnorm_plugin_api::{Button, ButtonState, Control, InputState, Trigger};
use serde::{Deserialize, Serialize};

use super::{
    super::{
        keyboard::Key as KeyboardKey, mouse::Action as MouseAction, system::Button as SystemButton,
    },
    device::models::DeviceDefinition,
    outputs,
};
use crate::settings::profile::PluginSlot;

/// 可用作按键绑定的抽象输入，包含可同时传递行程的扳机。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum GamepadButton {
    South,
    East,
    West,
    North,
    DpadUp,
    DpadRight,
    DpadDown,
    DpadLeft,
    LeftShoulder,
    RightShoulder,
    LeftTrigger,
    RightTrigger,
    LeftStick,
    RightStick,
    Select,
    Start,
    Home,
    Microphone,
    TouchpadClick,
    LeftFunction,
    RightFunction,
    LeftPaddle,
    RightPaddle,
}

impl GamepadButton {
    pub(crate) const COUNT: usize = Self::RightPaddle as usize + 1;
    pub(crate) const ALL: [Self; Self::COUNT] = [
        Self::South,
        Self::East,
        Self::West,
        Self::North,
        Self::DpadUp,
        Self::DpadRight,
        Self::DpadDown,
        Self::DpadLeft,
        Self::LeftShoulder,
        Self::RightShoulder,
        Self::LeftTrigger,
        Self::RightTrigger,
        Self::LeftStick,
        Self::RightStick,
        Self::Select,
        Self::Start,
        Self::Home,
        Self::Microphone,
        Self::TouchpadClick,
        Self::LeftFunction,
        Self::RightFunction,
        Self::LeftPaddle,
        Self::RightPaddle,
    ];

    pub(crate) const fn index(self) -> usize {
        self as usize
    }

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::South => "south",
            Self::East => "east",
            Self::West => "west",
            Self::North => "north",
            Self::DpadUp => "dpad_up",
            Self::DpadRight => "dpad_right",
            Self::DpadDown => "dpad_down",
            Self::DpadLeft => "dpad_left",
            Self::LeftShoulder => "left_shoulder",
            Self::RightShoulder => "right_shoulder",
            Self::LeftTrigger => "left_trigger",
            Self::RightTrigger => "right_trigger",
            Self::LeftStick => "left_stick",
            Self::RightStick => "right_stick",
            Self::Select => "select",
            Self::Start => "start",
            Self::Home => "home",
            Self::Microphone => "microphone",
            Self::TouchpadClick => "touchpad_click",
            Self::LeftFunction => "left_function",
            Self::RightFunction => "right_function",
            Self::LeftPaddle => "left_paddle",
            Self::RightPaddle => "right_paddle",
        }
    }

    pub(crate) fn plugin_slot(self) -> PluginSlot {
        PluginSlot::Button(self.index())
    }

    pub(crate) fn control(self) -> Control {
        Control::Button(match self {
            Self::South => Button::South,
            Self::East => Button::East,
            Self::West => Button::West,
            Self::North => Button::North,
            Self::DpadUp => Button::DpadUp,
            Self::DpadRight => Button::DpadRight,
            Self::DpadDown => Button::DpadDown,
            Self::DpadLeft => Button::DpadLeft,
            Self::LeftShoulder => Button::LeftShoulder,
            Self::RightShoulder => Button::RightShoulder,
            Self::LeftTrigger => return Control::Trigger(Trigger::Left),
            Self::RightTrigger => return Control::Trigger(Trigger::Right),
            Self::LeftStick => Button::LeftStick,
            Self::RightStick => Button::RightStick,
            Self::Select => Button::Select,
            Self::Start => Button::Start,
            Self::Home => Button::Home,
            Self::Microphone => Button::Microphone,
            Self::TouchpadClick => Button::TouchpadClick,
            Self::LeftFunction => Button::LeftFunction,
            Self::RightFunction => Button::RightFunction,
            Self::LeftPaddle => Button::LeftPaddle,
            Self::RightPaddle => Button::RightPaddle,
        })
    }

    pub(crate) fn trigger_index(self) -> Option<usize> {
        match self {
            Self::LeftTrigger => Some(0),
            Self::RightTrigger => Some(1),
            _ => None,
        }
    }

    pub(super) fn state(self, input: &InputState) -> ButtonState {
        match self.control() {
            Control::Button(button) => input.buttons.get(&button),
            Control::Trigger(trigger) => input.triggers.get(&trigger),
            Control::Stick(_) => unreachable!("绑定来源只能是按键或扳机"),
        }
        .copied()
        .unwrap_or_default()
    }

    pub(crate) fn insert(self, input: &mut InputState, state: ButtonState) {
        match self.control() {
            Control::Button(button) => {
                input.buttons.insert(button, state);
            }
            Control::Trigger(trigger) => {
                input.triggers.insert(trigger, state);
            }
            Control::Stick(_) => unreachable!("绑定来源只能是按键或扳机"),
        }
    }
}

impl std::fmt::Display for GamepadButton {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.name())
    }
}

impl From<GamepadButton> for Target {
    fn from(gamepad: GamepadButton) -> Self {
        Self::Gamepad { gamepad }
    }
}

/// 所有映射目标统一使用所属协议或设备类别作为唯一字段。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub(crate) enum Target {
    Gamepad {
        gamepad: GamepadButton,
    },
    Keyboard {
        keyboard: KeyboardKey,
    },
    Mouse {
        mouse: MouseAction,
    },
    System {
        system: SystemButton,
    },
    Plugin {
        plugin: crate::plugins::ButtonTarget,
    },
}

impl<'de> Deserialize<'de> for Target {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct TargetVisitor;

        impl<'de> serde::de::Visitor<'de> for TargetVisitor {
            type Value = Target;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str(i18n!(err_mapping_target_syntax))
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Target, A::Error> {
                let Some(field) = map.next_key::<String>()? else {
                    return Err(serde::de::Error::custom(i18n!(err_mapping_empty_target)));
                };
                // 直接读取具体枚举，保留键名n等值的类型提示，避免untagged缓存转换。
                let target = match field.as_str() {
                    "gamepad" => Target::Gamepad {
                        gamepad: map.next_value()?,
                    },
                    "keyboard" => Target::Keyboard {
                        keyboard: map.next_value()?,
                    },
                    "mouse" => Target::Mouse {
                        mouse: map.next_value()?,
                    },
                    "system" => Target::System {
                        system: map.next_value()?,
                    },
                    "plugin" => Target::Plugin {
                        plugin: map.next_value()?,
                    },
                    _ => {
                        return Err(serde::de::Error::custom(i18n!(
                            err_mapping_unknown_target,
                            field = field,
                            expected = i18n!(err_mapping_target_syntax)
                        )));
                    }
                };
                if map.next_key::<serde::de::IgnoredAny>()?.is_some() {
                    return Err(serde::de::Error::custom(i18n!(err_mapping_single_target)));
                }
                Ok(target)
            }
        }

        deserializer.deserialize_map(TargetVisitor)
    }
}

impl Target {
    /// 共享层检查输出能力；设备配置无需判断其它设备的目标类型。
    pub(crate) fn validate_for_device(
        self,
        device: &DeviceDefinition,
        role: &str,
    ) -> io::Result<()> {
        if let Self::Gamepad { gamepad: button } = self
            && !outputs::buttons(device.kind).contains(&button)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                i18n!(
                    err_mapping_unsupported_target,
                    device.name,
                    role = role,
                    button = button
                ),
            ));
        }
        Ok(())
    }
}
