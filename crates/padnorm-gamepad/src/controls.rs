//! 按键、轴、触摸板及其固定容量状态表。

use padnorm_plugin_api::Axis;
use padnorm_plugin_api::Button;
use padnorm_plugin_api::Control;
use serde::Deserialize;
use serde::Serialize;

/// 可用作按键绑定的抽象输入，包含可同时传递行程的扳机。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GamepadButton {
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
    pub const COUNT: usize = Self::RightPaddle as usize + 1;
    pub const ALL: [Self; Self::COUNT] = [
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
    pub(crate) const fn before(self) -> &'static [Self] {
        Self::ALL.split_at(self.index()).0
    }

    /// YAML 里的按键名回到抽象身份；名称解析只在本模块维护。
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|button| button.name() == name)
    }

    pub const fn name(self) -> &'static str {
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

    pub fn control(self) -> Control {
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

    pub const fn for_axis(axis: Axis) -> Option<Self> {
        match axis {
            Axis::LeftTrigger => Some(Self::LeftTrigger),
            Axis::RightTrigger => Some(Self::RightTrigger),
            _ => None,
        }
    }

    pub const fn trigger_axis(self) -> Option<Axis> {
        match self {
            Self::LeftTrigger => Some(Axis::LeftTrigger),
            Self::RightTrigger => Some(Axis::RightTrigger),
            _ => None,
        }
    }
}

/// 可触发按键行为的来源。触摸板动作和实体按键通过这一个身份查找绑定。
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum PressSource {
    Button(GamepadButton),
    Touchpad(TouchpadSide, TouchpadAction),
}

impl PressSource {
    const TOUCHPAD_ACTIONS: usize = TouchpadAction::ALL.len();
    pub const COUNT: usize =
        GamepadButton::COUNT + TouchpadSide::ALL.len() * Self::TOUCHPAD_ACTIONS;

    pub fn all() -> impl Iterator<Item = Self> {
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

    pub fn key(self) -> String {
        match self {
            Self::Button(button) => format!("button_{}", button.name()),
            Self::Touchpad(side, action) => format!("touchpad_{}_{}", side.name(), action.name()),
        }
    }

    pub fn output_button(self) -> GamepadButton {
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
pub struct PressTable<T>([T; PressSource::COUNT]);

impl<T: Default> Default for PressTable<T> {
    fn default() -> Self {
        Self::from_fn(|_| T::default())
    }
}

impl<T> PressTable<T> {
    pub fn from_fn(mut build: impl FnMut(PressSource) -> T) -> Self {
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

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum TouchpadSide {
    Left,
    Right,
    Whole,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum TouchpadAction {
    Touch,
    Press,
}

impl TouchpadSide {
    pub const ALL: [Self; 3] = [Self::Left, Self::Right, Self::Whole];
    pub const HALVES: [Self; 2] = [Self::Left, Self::Right];

    pub const fn is_active(self, split: bool) -> bool {
        matches!(self, Self::Left | Self::Right) == split
    }

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Whole => "whole",
        }
    }
}

impl TouchpadAction {
    pub const ALL: [Self; 2] = [Self::Touch, Self::Press];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Touch => "touch",
            Self::Press => "press",
        }
    }
}

/// 数组位置是内部细节，读取和写入统一使用轴身份。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct AxisTable<T>([T; Axis::ALL.len()]);

impl<T> AxisTable<T> {
    pub fn from_fn(build: impl FnMut(Axis) -> T) -> Self {
        Self(Axis::ALL.map(build))
    }
}

impl<T> std::ops::Index<Axis> for AxisTable<T> {
    type Output = T;

    fn index(&self, axis: Axis) -> &T {
        &self.0[axis as usize]
    }
}

impl<T> std::ops::IndexMut<Axis> for AxisTable<T> {
    fn index_mut(&mut self, axis: Axis) -> &mut T {
        &mut self.0[axis as usize]
    }
}
