//! 键盘映射状态到 Win32 事件的提交与释放。

use std::io;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    KEYEVENTF_SCANCODE, VK_PAUSE,
};

use super::{Key as KeyboardKey, State as KeyboardState};
use crate::mapping::send_input::{INPUT_TAG, send_input};

#[derive(Default)]
pub(crate) struct KeyboardOutput {
    held: KeyboardState,
}

impl KeyboardOutput {
    pub(crate) fn sync(&mut self, desired: KeyboardState) -> io::Result<()> {
        if desired == self.held {
            return Ok(());
        }
        // 先释放旧键，再按下新键；修饰键先按后松，避免同帧组合按键顺序错误。
        for pressed in [false, true] {
            let mut failure = None;
            for index in 0..KeyboardKey::ALL.len() {
                let key = KeyboardKey::ALL[if pressed {
                    index
                } else {
                    KeyboardKey::ALL.len() - 1 - index
                }];
                if desired.pressed(key) != pressed || self.held.pressed(key) == pressed {
                    continue;
                }
                let input = keyboard_input(key, pressed);
                if let Err(error) = send_input(&input, || {
                    let action = if pressed {
                        i18n!(err_input_press)
                    } else {
                        i18n!(err_input_release)
                    };
                    i18n!(err_input_keyboard, key = key, action = action)
                }) {
                    // 按下失败后立即停止，避免修饰键失败却继续输出普通键。
                    if pressed {
                        return Err(error);
                    }
                    failure.get_or_insert(error);
                    continue;
                }
                // 逐键记录成功事件；某键失败也继续释放其它键，未释放键由关闭路径重试。
                self.held.set(key, pressed);
            }
            if let Some(error) = failure {
                return Err(error);
            }
        }
        Ok(())
    }

    pub(crate) fn release(&mut self) -> io::Result<()> {
        self.sync(KeyboardState::default())
    }
}

fn keyboard_input(key: KeyboardKey, pressed: bool) -> INPUT {
    // Windows Scan 1 物理键位置；E0 前缀单独转为扩展标记，不能直接放入 wScan。
    let scan = match key {
        KeyboardKey::ControlLeft => 0x1d,
        KeyboardKey::ControlRight => 0xe01d,
        KeyboardKey::ShiftLeft => 0x2a,
        KeyboardKey::ShiftRight => 0x36,
        KeyboardKey::AltLeft => 0x38,
        KeyboardKey::AltRight => 0xe038,
        KeyboardKey::MetaLeft => 0xe05b,
        KeyboardKey::MetaRight => 0xe05c,
        KeyboardKey::A => 0x1e,
        KeyboardKey::B => 0x30,
        KeyboardKey::C => 0x2e,
        KeyboardKey::D => 0x20,
        KeyboardKey::E => 0x12,
        KeyboardKey::F => 0x21,
        KeyboardKey::G => 0x22,
        KeyboardKey::H => 0x23,
        KeyboardKey::I => 0x17,
        KeyboardKey::J => 0x24,
        KeyboardKey::K => 0x25,
        KeyboardKey::L => 0x26,
        KeyboardKey::M => 0x32,
        KeyboardKey::N => 0x31,
        KeyboardKey::O => 0x18,
        KeyboardKey::P => 0x19,
        KeyboardKey::Q => 0x10,
        KeyboardKey::R => 0x13,
        KeyboardKey::S => 0x1f,
        KeyboardKey::T => 0x14,
        KeyboardKey::U => 0x16,
        KeyboardKey::V => 0x2f,
        KeyboardKey::W => 0x11,
        KeyboardKey::X => 0x2d,
        KeyboardKey::Y => 0x15,
        KeyboardKey::Z => 0x2c,
        KeyboardKey::Digit0 => 0x0b,
        KeyboardKey::Digit1 => 0x02,
        KeyboardKey::Digit2 => 0x03,
        KeyboardKey::Digit3 => 0x04,
        KeyboardKey::Digit4 => 0x05,
        KeyboardKey::Digit5 => 0x06,
        KeyboardKey::Digit6 => 0x07,
        KeyboardKey::Digit7 => 0x08,
        KeyboardKey::Digit8 => 0x09,
        KeyboardKey::Digit9 => 0x0a,
        KeyboardKey::Escape => 0x01,
        KeyboardKey::F1 => 0x3b,
        KeyboardKey::F2 => 0x3c,
        KeyboardKey::F3 => 0x3d,
        KeyboardKey::F4 => 0x3e,
        KeyboardKey::F5 => 0x3f,
        KeyboardKey::F6 => 0x40,
        KeyboardKey::F7 => 0x41,
        KeyboardKey::F8 => 0x42,
        KeyboardKey::F9 => 0x43,
        KeyboardKey::F10 => 0x44,
        KeyboardKey::F11 => 0x57,
        KeyboardKey::F12 => 0x58,
        KeyboardKey::F13 => 0x64,
        KeyboardKey::F14 => 0x65,
        KeyboardKey::F15 => 0x66,
        KeyboardKey::F16 => 0x67,
        KeyboardKey::F17 => 0x68,
        KeyboardKey::F18 => 0x69,
        KeyboardKey::F19 => 0x6a,
        KeyboardKey::F20 => 0x6b,
        KeyboardKey::F21 => 0x6c,
        KeyboardKey::F22 => 0x6d,
        KeyboardKey::F23 => 0x6e,
        KeyboardKey::F24 => 0x76,
        KeyboardKey::PrintScreen => 0xe037,
        KeyboardKey::ScrollLock => 0x46,
        // Pause 使用 E1 序列，不能套用 E0 标记；通过虚拟键交由 Windows 编码。
        KeyboardKey::Pause => 0,
        KeyboardKey::Backquote => 0x29,
        KeyboardKey::Minus => 0x0c,
        KeyboardKey::Equal => 0x0d,
        KeyboardKey::Backspace => 0x0e,
        KeyboardKey::Tab => 0x0f,
        KeyboardKey::BracketLeft => 0x1a,
        KeyboardKey::BracketRight => 0x1b,
        KeyboardKey::Backslash => 0x2b,
        KeyboardKey::CapsLock => 0x3a,
        KeyboardKey::Semicolon => 0x27,
        KeyboardKey::Quote => 0x28,
        KeyboardKey::Enter => 0x1c,
        KeyboardKey::Comma => 0x33,
        KeyboardKey::Period => 0x34,
        KeyboardKey::Slash => 0x35,
        KeyboardKey::Space => 0x39,
        KeyboardKey::ContextMenu => 0xe05d,
        KeyboardKey::Insert => 0xe052,
        KeyboardKey::Delete => 0xe053,
        KeyboardKey::Home => 0xe047,
        KeyboardKey::End => 0xe04f,
        KeyboardKey::PageUp => 0xe049,
        KeyboardKey::PageDown => 0xe051,
        KeyboardKey::ArrowUp => 0xe048,
        KeyboardKey::ArrowDown => 0xe050,
        KeyboardKey::ArrowLeft => 0xe04b,
        KeyboardKey::ArrowRight => 0xe04d,
        KeyboardKey::NumLock => 0x45,
        KeyboardKey::Numpad0 => 0x52,
        KeyboardKey::Numpad1 => 0x4f,
        KeyboardKey::Numpad2 => 0x50,
        KeyboardKey::Numpad3 => 0x51,
        KeyboardKey::Numpad4 => 0x4b,
        KeyboardKey::Numpad5 => 0x4c,
        KeyboardKey::Numpad6 => 0x4d,
        KeyboardKey::Numpad7 => 0x47,
        KeyboardKey::Numpad8 => 0x48,
        KeyboardKey::Numpad9 => 0x49,
        KeyboardKey::NumpadDivide => 0xe035,
        KeyboardKey::NumpadMultiply => 0x37,
        KeyboardKey::NumpadSubtract => 0x4a,
        KeyboardKey::NumpadAdd => 0x4e,
        KeyboardKey::NumpadEnter => 0xe01c,
        KeyboardKey::NumpadDecimal => 0x53,
        KeyboardKey::IntlBackslash => 0x56,
        KeyboardKey::VolumeMute => 0xe020,
        KeyboardKey::VolumeDown => 0xe02e,
        KeyboardKey::VolumeUp => 0xe030,
        KeyboardKey::MediaPlayPause => 0xe022,
        KeyboardKey::MediaStop => 0xe024,
        KeyboardKey::MediaTrackNext => 0xe019,
        KeyboardKey::MediaTrackPrevious => 0xe010,
    };
    let flags = if key == KeyboardKey::Pause {
        0
    } else {
        KEYEVENTF_SCANCODE
            | if scan & 0xff00 == 0xe000 {
                KEYEVENTF_EXTENDEDKEY
            } else {
                0
            }
    };
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: if key == KeyboardKey::Pause {
                    VK_PAUSE
                } else {
                    0
                },
                wScan: scan & 0xff,
                dwFlags: flags | if pressed { 0 } else { KEYEVENTF_KEYUP },
                time: 0,
                dwExtraInfo: INPUT_TAG,
            },
        },
    }
}

impl Drop for KeyboardOutput {
    fn drop(&mut self) {
        if let Err(error) = self.release() {
            eprintln!("{}", i18n!(err_input_keyboard_release, error = error));
        }
    }
}

#[cfg(test)]
#[path = "../../../../tests/src/mapping/keyboard/outputs/mod_test.rs"]
mod tests;
