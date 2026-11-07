//! 鼠标目标与各输入源合并后的期望状态。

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
            Self::Left => "鼠标左键",
            Self::Right => "鼠标右键",
            Self::Middle => "鼠标中键",
            Self::X1 => "鼠标侧键 1 / 后退",
            Self::X2 => "鼠标侧键 2 / 前进",
            Self::WheelUp => "滚轮向上",
            Self::WheelDown => "滚轮向下",
            Self::WheelLeft => "滚轮向左",
            Self::WheelRight => "滚轮向右",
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
