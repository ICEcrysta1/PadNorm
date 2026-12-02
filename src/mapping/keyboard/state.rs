//! 键盘目标与各输入源合并后的期望状态。

use std::fmt;

use padnorm_i18n::display;
use serde::Deserialize;
use serde::Serialize;

// 修饰键排在前面，输出时先按修饰键，释放时采用相反顺序。
macro_rules! keys {
    ($($key:ident),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub(crate) enum Key { $($key),+ }

        impl Key {
            pub(crate) const ALL: &'static [Self] = &[$(Self::$key),+];

            pub(crate) const fn native_name(self) -> &'static str {
                match self {
                    $(Self::$key => stringify!($key)),+
                }
            }
        }
    };
}

keys! {
    ControlLeft, ControlRight, ShiftLeft, ShiftRight, AltLeft, AltRight, MetaLeft, MetaRight, A, B,
    C, D, E, F, G, H, I, J, K, L,
    M, N, O, P, Q, R, S, T, U, V,
    W, X, Y, Z, Digit0, Digit1, Digit2, Digit3, Digit4, Digit5,
    Digit6, Digit7, Digit8, Digit9, Escape, F1, F2, F3, F4, F5,
    F6, F7, F8, F9, F10, F11, F12, F13, F14, F15,
    F16, F17, F18, F19, F20, F21, F22, F23, F24, PrintScreen,
    ScrollLock, Pause, Backquote, Minus, Equal, Backspace, Tab, BracketLeft, BracketRight, Backslash,
    CapsLock, Semicolon, Quote, Enter, Comma, Period, Slash, Space, ContextMenu, Insert,
    Delete, Home, End, PageUp, PageDown, ArrowUp, ArrowDown, ArrowLeft, ArrowRight, NumLock,
    Numpad0, Numpad1, Numpad2, Numpad3, Numpad4, Numpad5, Numpad6, Numpad7, Numpad8, Numpad9,
    NumpadDivide, NumpadMultiply, NumpadSubtract, NumpadAdd, NumpadEnter, NumpadDecimal, IntlBackslash, VolumeMute, VolumeDown, VolumeUp,
    MediaPlayPause, MediaStop, MediaTrackNext, MediaTrackPrevious,
}

impl fmt::Display for Key {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(display::keyboard_key(self.native_name()))
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct State {
    held: [u64; Key::ALL.len().div_ceil(64)],
}

impl State {
    pub(in crate::mapping) fn press(&mut self, key: Key) {
        self.set(key, true);
    }

    pub(crate) fn pressed(&self, key: Key) -> bool {
        self.held[key as usize / 64] & (1 << (key as usize % 64)) != 0
    }

    pub(crate) fn set(&mut self, key: Key, pressed: bool) {
        let word = &mut self.held[key as usize / 64];
        let mask = 1 << (key as usize % 64);
        if pressed {
            *word |= mask;
        } else {
            *word &= !mask;
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/src/mapping/keyboard/state_test.rs"]
mod tests;
