//! 鼠标目标与各输入源合并后的期望状态。

use padnorm_message::Text;
use padnorm_message::ToText;
use padnorm_message::message;
use serde::Deserialize;
use serde::Serialize;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Left,
    Right,
    Middle,
    X1,
    X2,
    WheelUp,
    WheelDown,
    WheelLeft,
    WheelRight,
}

impl Action {
    pub const ALL: &'static [Self] = &[
        Self::Left,
        Self::Right,
        Self::Middle,
        Self::X1,
        Self::X2,
        Self::WheelUp,
        Self::WheelDown,
        Self::WheelLeft,
        Self::WheelRight,
    ];
}

impl ToText for Action {
    fn to_text(&self) -> Text {
        match self {
            Self::Left => message::mouse_left(),
            Self::Right => message::mouse_right(),
            Self::Middle => message::mouse_middle(),
            Self::X1 => message::mouse_x1(),
            Self::X2 => message::mouse_x2(),
            Self::WheelUp => message::mouse_wheel_up(),
            Self::WheelDown => message::mouse_wheel_down(),
            Self::WheelLeft => message::mouse_wheel_left(),
            Self::WheelRight => message::mouse_wheel_right(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct State {
    held: u16,
}

impl State {
    #[cfg(all(padnorm_desktop, not(padnorm_uinput)))]
    pub(crate) fn report(self, previous: Self) -> padnorm_viiper::MouseState {
        use Action::*;
        let tick = |action| i16::from(self.pressed(action) && !previous.pressed(action));
        padnorm_viiper::MouseState {
            buttons: [Left, Right, Middle, X1, X2]
                .into_iter()
                .enumerate()
                .fold(0, |bits, (index, action)| {
                    bits | (u8::from(self.pressed(action)) << index)
                }),
            wheel: tick(WheelUp) - tick(WheelDown),
            pan: tick(WheelRight) - tick(WheelLeft),
            ..Default::default()
        }
    }

    pub(in crate::mapping) fn press(&mut self, action: Action) {
        self.set(action, true);
    }

    pub(crate) fn pressed(self, action: Action) -> bool {
        self.held & (1 << action as u8) != 0
    }

    pub(crate) fn set(&mut self, action: Action, pressed: bool) {
        let mask = 1 << action as u8;
        if pressed {
            self.held |= mask;
        } else {
            self.held &= !mask;
        }
    }
}
