//! 按键、轴、触摸板及其固定容量状态表。

use padnorm_plugin_api::Axis;
use padnorm_plugin_api::Button;
use padnorm_plugin_api::Control;
use serde::Deserialize;
use serde::Serialize;

// 顺序同时决定按键状态表的下标和各型号的按键范围。
macro_rules! gamepad_buttons {
    ($($button:ident => $kind:ident, $name:literal);+ $(;)?) => {
        /// 可用作按键绑定的抽象输入，包含可同时传递行程的扳机。
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
        pub enum GamepadButton {
            $(#[serde(rename = $name)] $button),+
        }

        impl GamepadButton {
            pub const COUNT: usize = [$($name),+].len();
            pub const ALL: [Self; Self::COUNT] = [$(Self::$button),+];

            pub const fn name(self) -> &'static str {
                match self { $(Self::$button => $name),+ }
            }

            pub fn from_name(name: &str) -> Option<Self> {
                match name {
                    $($name => Some(Self::$button),)+
                    _ => None,
                }
            }

            pub fn control(self) -> Control {
                match self { $(Self::$button => Control::$kind($kind::$button)),+ }
            }
        }
    };
}

gamepad_buttons! {
    South => Button, "south";
    East => Button, "east";
    West => Button, "west";
    North => Button, "north";
    DpadUp => Button, "dpad_up";
    DpadRight => Button, "dpad_right";
    DpadDown => Button, "dpad_down";
    DpadLeft => Button, "dpad_left";
    LeftShoulder => Button, "left_shoulder";
    RightShoulder => Button, "right_shoulder";
    LeftTrigger => Axis, "left_trigger";
    RightTrigger => Axis, "right_trigger";
    LeftStick => Button, "left_stick";
    RightStick => Button, "right_stick";
    Select => Button, "select";
    Start => Button, "start";
    Home => Button, "home";
    Microphone => Button, "microphone";
    TouchpadClick => Button, "touchpad_click";
    LeftFunction => Button, "left_function";
    RightFunction => Button, "right_function";
    LeftPaddle => Button, "left_paddle";
    RightPaddle => Button, "right_paddle";
}

impl GamepadButton {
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
