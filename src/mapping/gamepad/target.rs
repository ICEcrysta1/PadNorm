//! 抽象按键身份与绑定目标。

use std::io;

#[cfg(padnorm_desktop)]
use padnorm_message::message;
use padnorm_plugin_api::Button;
use padnorm_plugin_api::Control;
use serde::Deserialize;
use serde::Serialize;

use super::super::keyboard::Key as KeyboardKey;
use super::super::mouse::Action as MouseAction;
use super::super::system::Button as SystemButton;
use super::Axis;
use super::TouchpadAction;
use super::TouchpadSide;
use super::device::models::DeviceDefinition;
use super::device::models::DeviceKind;
use crate::mapping::TargetRole;
use crate::mapping::ValidationError;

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

    const fn index(self) -> usize {
        self as usize
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "输出协议的内置范围在控件归属处切分。"
    )]
    pub(in crate::mapping::gamepad) const fn before(self) -> &'static [Self] {
        Self::ALL.split_at(self.index()).0
    }

    /// YAML 里的按键名回到抽象身份；名称解析只在本模块维护。
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|button| button.name() == name)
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

    #[cfg(padnorm_desktop)]
    pub(crate) fn label(self, model: DeviceKind) -> padnorm_message::Text {
        let xbox = model == DeviceKind::Xbox360 && model.output_buttons().contains(&self);
        match (xbox, self) {
            (_, Self::DpadUp) => message::mapping_dpad_up(),
            (_, Self::DpadRight) => message::mapping_dpad_right(),
            (_, Self::DpadDown) => message::mapping_dpad_down(),
            (_, Self::DpadLeft) => message::mapping_dpad_left(),
            (true, Self::South) => message::xbox_a(),
            (true, Self::East) => message::xbox_b(),
            (true, Self::West) => message::xbox_x(),
            (true, Self::North) => message::xbox_y(),
            (true, Self::LeftShoulder) => message::xbox_lb(),
            (true, Self::RightShoulder) => message::xbox_rb(),
            (true, Self::LeftTrigger) => message::xbox_lt(),
            (true, Self::RightTrigger) => message::xbox_rt(),
            (true, Self::LeftStick) => message::xbox_ls(),
            (true, Self::RightStick) => message::xbox_rs(),
            (true, Self::Select) => message::xbox_back(),
            (true, Self::Start) => message::xbox_start(),
            (true, Self::Home) => message::xbox_guide(),
            (false, Self::South) => message::dualsense_cross(),
            (false, Self::East) => message::dualsense_circle(),
            (false, Self::West) => message::dualsense_square(),
            (false, Self::North) => message::dualsense_triangle(),
            (false, Self::LeftShoulder) => message::dualsense_l1(),
            (false, Self::RightShoulder) => message::dualsense_r1(),
            (false, Self::LeftTrigger) => message::dualsense_l2(),
            (false, Self::RightTrigger) => message::dualsense_r2(),
            (false, Self::LeftStick) => message::dualsense_l3(),
            (false, Self::RightStick) => message::dualsense_r3(),
            (false, Self::Select) => message::dualsense_create(),
            (false, Self::Start) => message::dualsense_options(),
            (false, Self::Home) => message::dualsense_ps(),
            (_, Self::Microphone) => message::dualsense_mute(),
            (_, Self::TouchpadClick) => message::dualsense_touchpad_press(),
            (_, Self::LeftFunction) => message::dualsense_fn_left(),
            (_, Self::RightFunction) => message::dualsense_fn_right(),
            (_, Self::LeftPaddle) => message::dualsense_rear_left(),
            (_, Self::RightPaddle) => message::dualsense_rear_right(),
        }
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
            Self::LeftTrigger => return Control::Axis(Axis::LeftTrigger),
            Self::RightTrigger => return Control::Axis(Axis::RightTrigger),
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

    pub(crate) const fn for_axis(axis: Axis) -> Option<Self> {
        match axis {
            Axis::LeftTrigger => Some(Self::LeftTrigger),
            Axis::RightTrigger => Some(Self::RightTrigger),
            _ => None,
        }
    }

    pub(crate) const fn trigger_axis(self) -> Option<Axis> {
        match self {
            Self::LeftTrigger => Some(Axis::LeftTrigger),
            Self::RightTrigger => Some(Axis::RightTrigger),
            _ => None,
        }
    }
}

/// 可触发按键行为的来源。触摸板动作和实体按键通过这一个身份查找绑定。
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum PressSource {
    Button(GamepadButton),
    Touchpad(TouchpadSide, TouchpadAction),
}

impl PressSource {
    const TOUCHPAD_ACTIONS: usize = TouchpadAction::ALL.len();
    pub(in crate::mapping) const COUNT: usize =
        GamepadButton::COUNT + TouchpadSide::ALL.len() * Self::TOUCHPAD_ACTIONS;

    pub(crate) fn all() -> impl Iterator<Item = Self> {
        (0..Self::COUNT).map(Self::from_slot)
    }

    fn from_slot(index: usize) -> Self {
        if let Some(&button) = GamepadButton::ALL.get(index) {
            return Self::Button(button);
        }
        let index = index - GamepadButton::COUNT;
        Self::Touchpad(
            TouchpadSide::ALL[index / Self::TOUCHPAD_ACTIONS],
            TouchpadAction::ALL[index % Self::TOUCHPAD_ACTIONS],
        )
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "只在统一来源表内部将实体按键换算为位置。"
    )]
    fn slot(self) -> usize {
        match self {
            Self::Button(button) => button.index(),
            Self::Touchpad(side, action) => {
                GamepadButton::COUNT + side.index() * Self::TOUCHPAD_ACTIONS + action.index()
            }
        }
    }

    pub(crate) fn key(self) -> String {
        match self {
            Self::Button(button) => format!("button_{}", button.name()),
            Self::Touchpad(side, action) => format!("touchpad_{}_{}", side.name(), action.name()),
        }
    }

    pub(crate) fn output_button(self) -> GamepadButton {
        match self {
            Self::Button(button) => button,
            Self::Touchpad(..) => GamepadButton::TouchpadClick,
        }
    }
}

impl From<GamepadButton> for PressSource {
    fn from(button: GamepadButton) -> Self {
        Self::Button(button)
    }
}

/// 固定容量的逐帧状态，调用者只使用控件身份。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::mapping) struct PressTable<T>([T; PressSource::COUNT]);

impl<T: Default> Default for PressTable<T> {
    fn default() -> Self {
        Self::from_fn(|_| T::default())
    }
}

impl<T> PressTable<T> {
    pub(in crate::mapping) fn from_fn(mut build: impl FnMut(PressSource) -> T) -> Self {
        Self(std::array::from_fn(|slot| {
            build(PressSource::from_slot(slot))
        }))
    }
}

impl<T> std::ops::Index<PressSource> for PressTable<T> {
    type Output = T;

    fn index(&self, source: PressSource) -> &T {
        &self.0[source.slot()]
    }
}

impl<T> std::ops::IndexMut<PressSource> for PressTable<T> {
    fn index_mut(&mut self, source: PressSource) -> &mut T {
        &mut self.0[source.slot()]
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
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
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
                std::fmt::Display::fmt(&ValidationError::TargetSyntax, formatter)
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Target, A::Error> {
                let Some(field) = map.next_key::<String>()? else {
                    return Err(serde::de::Error::custom(ValidationError::EmptyTarget));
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
                        return Err(serde::de::Error::custom(ValidationError::UnknownTarget(
                            field,
                        )));
                    }
                };
                if map.next_key::<serde::de::IgnoredAny>()?.is_some() {
                    return Err(serde::de::Error::custom(ValidationError::SingleTarget));
                }
                Ok(target)
            }
        }

        deserializer.deserialize_map(TargetVisitor)
    }
}

impl Target {
    pub(crate) fn is_supported_by(&self, output: DeviceKind) -> bool {
        match self {
            Self::Gamepad { gamepad } => output.output_buttons().contains(gamepad),
            _ => true,
        }
    }

    /// 共享层检查输出能力；设备配置无需判断其它设备的目标类型。
    pub(crate) fn validate_for_device(
        &self,
        device: &DeviceDefinition,
        role: TargetRole,
    ) -> io::Result<()> {
        let Self::Gamepad { gamepad: button } = self else {
            return Ok(());
        };
        if !device.supports_output_button(*button) {
            return Err(ValidationError::UnsupportedTarget {
                device: device.name,
                role,
                button: *button,
            }
            .into());
        }
        Ok(())
    }
}
