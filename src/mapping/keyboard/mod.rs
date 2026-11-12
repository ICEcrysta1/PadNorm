//! 键盘目标与各输入源合并后的期望状态。

use serde::{Deserialize, Serialize};
use std::fmt;

// 一处声明键名、显示名称和完整集合，不为每个键建立模块。
macro_rules! keys {
    ($($key:ident => $label:expr),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub(crate) enum Key { $($key),+ }

        impl Key {
            pub(crate) const ALL: &'static [Self] = &[$(Self::$key),+];
        }

        impl fmt::Display for Key {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(match self { $(Self::$key => $label),+ })
            }
        }
    };
}

keys! {
    // 修饰键排在前面，输出时先按修饰键，释放时采用相反顺序。
    ControlLeft => i18n!(key_control_left), ControlRight => i18n!(key_control_right),
    ShiftLeft => i18n!(key_shift_left), ShiftRight => i18n!(key_shift_right),
    AltLeft => i18n!(key_alt_left), AltRight => i18n!(key_alt_right),
    MetaLeft => i18n!(key_meta_left), MetaRight => i18n!(key_meta_right),
    A => "A", B => "B", C => "C", D => "D", E => "E", F => "F",
    G => "G", H => "H", I => "I", J => "J", K => "K", L => "L",
    M => "M", N => "N", O => "O", P => "P", Q => "Q", R => "R",
    S => "S", T => "T", U => "U", V => "V", W => "W", X => "X",
    Y => "Y", Z => "Z",
    Digit0 => "0", Digit1 => "1", Digit2 => "2", Digit3 => "3", Digit4 => "4",
    Digit5 => "5", Digit6 => "6", Digit7 => "7", Digit8 => "8", Digit9 => "9",
    Escape => "Esc",
    F1 => "F1", F2 => "F2", F3 => "F3", F4 => "F4", F5 => "F5", F6 => "F6",
    F7 => "F7", F8 => "F8", F9 => "F9", F10 => "F10", F11 => "F11", F12 => "F12",
    F13 => "F13", F14 => "F14", F15 => "F15", F16 => "F16", F17 => "F17", F18 => "F18",
    F19 => "F19", F20 => "F20", F21 => "F21", F22 => "F22", F23 => "F23", F24 => "F24",
    PrintScreen => "Print Screen", ScrollLock => "Scroll Lock", Pause => "Pause",
    Backquote => "`", Minus => "-", Equal => "=", Backspace => "Backspace",
    Tab => "Tab", BracketLeft => "[", BracketRight => "]", Backslash => "\\",
    CapsLock => "Caps Lock", Semicolon => ";", Quote => "'", Enter => "Enter",
    Comma => ",", Period => ".", Slash => "/", Space => i18n!(key_space),
    ContextMenu => i18n!(key_context_menu), Insert => "Insert", Delete => "Delete",
    Home => "Home", End => "End", PageUp => "Page Up", PageDown => "Page Down",
    ArrowUp => "↑", ArrowDown => "↓", ArrowLeft => "←", ArrowRight => "→",
    NumLock => "Num Lock",
    Numpad0 => i18n!(key_numpad0), Numpad1 => i18n!(key_numpad1), Numpad2 => i18n!(key_numpad2),
    Numpad3 => i18n!(key_numpad3), Numpad4 => i18n!(key_numpad4), Numpad5 => i18n!(key_numpad5),
    Numpad6 => i18n!(key_numpad6), Numpad7 => i18n!(key_numpad7), Numpad8 => i18n!(key_numpad8), Numpad9 => i18n!(key_numpad9),
    NumpadDivide => i18n!(key_numpad_divide), NumpadMultiply => i18n!(key_numpad_multiply),
    NumpadSubtract => i18n!(key_numpad_subtract), NumpadAdd => i18n!(key_numpad_add),
    NumpadEnter => i18n!(key_numpad_enter), NumpadDecimal => i18n!(key_numpad_decimal),
    IntlBackslash => "ISO \\",
    VolumeMute => i18n!(key_volume_mute), VolumeDown => i18n!(key_volume_down), VolumeUp => i18n!(key_volume_up),
    MediaPlayPause => i18n!(key_media_play_pause), MediaStop => i18n!(key_media_stop),
    MediaTrackNext => i18n!(key_media_track_next), MediaTrackPrevious => i18n!(key_media_track_previous),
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
mod tests {
    use super::*;

    #[test]
    fn keys_keep_independent_state_across_bitset_words() {
        let mut state = State::default();
        for &key in Key::ALL {
            assert!(!state.pressed(key));
            state.press(key);
        }
        for (index, &key) in Key::ALL.iter().enumerate() {
            assert!(state.pressed(key));
            state.set(key, false);
            assert!(Key::ALL[..=index].iter().all(|&key| !state.pressed(key)));
            assert!(Key::ALL[index + 1..].iter().all(|&key| state.pressed(key)));
        }
        assert_eq!(state, State::default());
    }
}
