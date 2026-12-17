//! 键盘目标与各输入源合并后的期望状态。

use padnorm_message::Text;
use padnorm_message::ToText;
use serde::Deserialize;
use serde::Serialize;

// 修饰键排在前面，输出时先按修饰键，释放时采用相反顺序。
macro_rules! keys {
    ($($key:ident = $usage:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum Key { $($key),+ }

        impl Key {
            pub const ALL: &'static [Self] = &[$(Self::$key),+];

            #[cfg(all(padnorm_desktop, not(padnorm_uinput)))]
            const fn usage(self) -> u8 {
                match self {
                    $(Self::$key => $usage),+
                }
            }

            pub(crate) const fn native_name(self) -> &'static str {
                match self {
                    $(Self::$key => stringify!($key)),+
                }
            }
        }
    };
}

// 物理键按 USB HID 用法编码，媒体键沿用 VIIPER 的位图位置。
keys! {
    ControlLeft = 0xe0, ControlRight = 0xe4, ShiftLeft = 0xe1, ShiftRight = 0xe5,
    AltLeft = 0xe2, AltRight = 0xe6, MetaLeft = 0xe3, MetaRight = 0xe7,
    A = 0x04, B = 0x05, C = 0x06, D = 0x07,
    E = 0x08, F = 0x09, G = 0x0a, H = 0x0b,
    I = 0x0c, J = 0x0d, K = 0x0e, L = 0x0f,
    M = 0x10, N = 0x11, O = 0x12, P = 0x13,
    Q = 0x14, R = 0x15, S = 0x16, T = 0x17,
    U = 0x18, V = 0x19, W = 0x1a, X = 0x1b,
    Y = 0x1c, Z = 0x1d, Digit0 = 0x27, Digit1 = 0x1e,
    Digit2 = 0x1f, Digit3 = 0x20, Digit4 = 0x21, Digit5 = 0x22,
    Digit6 = 0x23, Digit7 = 0x24, Digit8 = 0x25, Digit9 = 0x26,
    Escape = 0x29, F1 = 0x3a, F2 = 0x3b, F3 = 0x3c,
    F4 = 0x3d, F5 = 0x3e, F6 = 0x3f, F7 = 0x40,
    F8 = 0x41, F9 = 0x42, F10 = 0x43, F11 = 0x44,
    F12 = 0x45, F13 = 0x68, F14 = 0x69, F15 = 0x6a,
    F16 = 0x6b, F17 = 0x6c, F18 = 0x6d, F19 = 0x6e,
    F20 = 0x6f, F21 = 0x70, F22 = 0x71, F23 = 0x72,
    F24 = 0x73, PrintScreen = 0x46, ScrollLock = 0x47, Pause = 0x48,
    Backquote = 0x35, Minus = 0x2d, Equal = 0x2e, Backspace = 0x2a,
    Tab = 0x2b, BracketLeft = 0x2f, BracketRight = 0x30, Backslash = 0x31,
    CapsLock = 0x39, Semicolon = 0x33, Quote = 0x34, Enter = 0x28,
    Comma = 0x36, Period = 0x37, Slash = 0x38, Space = 0x2c,
    ContextMenu = 0x65, Insert = 0x49, Delete = 0x4c, Home = 0x4a,
    End = 0x4d, PageUp = 0x4b, PageDown = 0x4e, ArrowUp = 0x52,
    ArrowDown = 0x51, ArrowLeft = 0x50, ArrowRight = 0x4f, NumLock = 0x53,
    Numpad0 = 0x62, Numpad1 = 0x59, Numpad2 = 0x5a, Numpad3 = 0x5b,
    Numpad4 = 0x5c, Numpad5 = 0x5d, Numpad6 = 0x5e, Numpad7 = 0x5f,
    Numpad8 = 0x60, Numpad9 = 0x61, NumpadDivide = 0x54, NumpadMultiply = 0x55,
    NumpadSubtract = 0x56, NumpadAdd = 0x57, NumpadEnter = 0x58, NumpadDecimal = 0x63,
    IntlBackslash = 0x64, VolumeMute = 0x7f, VolumeDown = 0x81, VolumeUp = 0x80,
    MediaPlayPause = 0xe8, MediaStop = 0xe9, MediaTrackNext = 0xeb, MediaTrackPrevious = 0xec,
}

impl ToText for Key {
    fn to_text(&self) -> Text {
        Text::keyboard_key(self.native_name())
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct State {
    held: [u64; Key::ALL.len().div_ceil(64)],
}

impl State {
    #[cfg(all(padnorm_desktop, not(padnorm_uinput)))]
    pub(crate) fn report(self) -> padnorm_viiper::KeyboardState {
        let mut state = padnorm_viiper::KeyboardState::default();
        for &key in Key::ALL {
            if self.pressed(key) {
                state.press(key.usage());
            }
        }
        state
    }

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
