//! 鼠标目标与各输入源合并后的期望状态。

#[cfg(windows)]
pub(crate) mod outputs;

use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Action {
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
    pub(crate) const ALL: &'static [Self] = &[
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

impl fmt::Display for Action {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Left => i18n!(mouse_left),
            Self::Right => i18n!(mouse_right),
            Self::Middle => i18n!(mouse_middle),
            Self::X1 => i18n!(mouse_x1),
            Self::X2 => i18n!(mouse_x2),
            Self::WheelUp => i18n!(mouse_wheel_up),
            Self::WheelDown => i18n!(mouse_wheel_down),
            Self::WheelLeft => i18n!(mouse_wheel_left),
            Self::WheelRight => i18n!(mouse_wheel_right),
        })
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct State {
    held: u16,
}

impl State {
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
