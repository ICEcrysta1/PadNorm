//! 键鼠映射输出；仅发送本实例持有的状态变化，滚轮按合并后的上升沿输出。

#![cfg(windows)]

use std::{io, mem::size_of};

use windows_sys::Win32::{
    Foundation::SetLastError,
    UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
        KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN,
        MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN,
        MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, MOUSEINPUT,
        SendInput, VK_PAUSE,
    },
    UI::WindowsAndMessaging::{WHEEL_DELTA, XBUTTON1, XBUTTON2},
};

use crate::mapping::{
    keyboard::{Key as KeyboardKey, State as KeyboardState},
    mouse::{Action as MouseAction, State as MouseState},
};

/// 便于诊断进程仅识别 PadNorm 注入的键鼠事件。
pub(crate) const INPUT_TAG: usize = 0x504e_4b42;

fn send_input(input: &INPUT, context: impl FnOnce() -> String) -> io::Result<()> {
    let sent = unsafe {
        SetLastError(0);
        SendInput(1, input, size_of::<INPUT>() as i32)
    };
    if sent == 1 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    let context = context();
    Err(if error.raw_os_error().is_some_and(|code| code != 0) {
        io::Error::new(
            error.kind(),
            i18n!(err_input_send_failed, context = context, error = error),
        )
    } else {
        io::Error::other(i18n!(err_input_rejected, context = context, sent = sent))
    })
}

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

#[derive(Default)]
pub(crate) struct MouseOutput {
    held: MouseState,
}

impl MouseOutput {
    pub(crate) fn sync(&mut self, desired: MouseState) -> io::Result<()> {
        if desired == self.held {
            return Ok(());
        }
        for pressed in [false, true] {
            let mut failure = None;
            for &action in MouseAction::ALL {
                if desired.pressed(action) != pressed || self.held.pressed(action) == pressed {
                    continue;
                }
                if let Some(input) = mouse_input(action, pressed)
                    && let Err(error) = send_input(&input, || {
                        let verb = if pressed {
                            i18n!(err_input_output)
                        } else {
                            i18n!(err_input_release)
                        };
                        i18n!(err_input_mouse, action = action, verb = verb)
                    })
                {
                    if pressed {
                        return Err(error);
                    }
                    failure.get_or_insert(error);
                    continue;
                }
                // 滚轮松开只重置上升沿；按钮仅记录成功事件，释放失败由关闭路径重试。
                self.held.set(action, pressed);
            }
            if let Some(error) = failure {
                return Err(error);
            }
        }
        Ok(())
    }

    pub(crate) fn release(&mut self) -> io::Result<()> {
        self.sync(MouseState::default())
    }
}

fn mouse_input(action: MouseAction, pressed: bool) -> Option<INPUT> {
    if !pressed
        && matches!(
            action,
            MouseAction::WheelUp
                | MouseAction::WheelDown
                | MouseAction::WheelLeft
                | MouseAction::WheelRight
        )
    {
        return None;
    }
    let negative_delta = (-(WHEEL_DELTA as i32)) as u32;
    let (down, up, data) = match action {
        MouseAction::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0),
        MouseAction::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, 0),
        MouseAction::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, 0),
        MouseAction::X1 => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, u32::from(XBUTTON1)),
        MouseAction::X2 => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, u32::from(XBUTTON2)),
        MouseAction::WheelUp => (MOUSEEVENTF_WHEEL, MOUSEEVENTF_WHEEL, WHEEL_DELTA),
        MouseAction::WheelDown => (MOUSEEVENTF_WHEEL, MOUSEEVENTF_WHEEL, negative_delta),
        MouseAction::WheelLeft => (MOUSEEVENTF_HWHEEL, MOUSEEVENTF_HWHEEL, negative_delta),
        MouseAction::WheelRight => (MOUSEEVENTF_HWHEEL, MOUSEEVENTF_HWHEEL, WHEEL_DELTA),
    };
    Some(INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: data,
                dwFlags: if pressed { down } else { up },
                time: 0,
                dwExtraInfo: INPUT_TAG,
            },
        },
    })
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

impl Drop for MouseOutput {
    fn drop(&mut self) {
        if let Err(error) = self.release() {
            eprintln!("{}", i18n!(err_input_mouse_release, error = error));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_events_preserve_physical_key_identity_and_keyup_flags() {
        let mut identities = std::collections::BTreeSet::new();
        for &key in KeyboardKey::ALL {
            let down = keyboard_input(key, true);
            let up = keyboard_input(key, false);
            assert_eq!(down.r#type, INPUT_KEYBOARD);
            let down = unsafe { down.Anonymous.ki };
            let up = unsafe { up.Anonymous.ki };
            assert!(
                identities.insert((down.wVk, down.wScan, down.dwFlags)),
                "{key}"
            );
            assert_eq!((down.wVk, down.wScan), (up.wVk, up.wScan));
            assert_eq!(up.dwFlags, down.dwFlags | KEYEVENTF_KEYUP);
            assert_eq!(down.dwExtraInfo, INPUT_TAG);
            assert_eq!(down.time, 0);
        }
        for (key, scan, extended) in [
            (KeyboardKey::N, 0x31, false),
            (KeyboardKey::ControlLeft, 0x1d, false),
            (KeyboardKey::ControlRight, 0x1d, true),
            (KeyboardKey::Enter, 0x1c, false),
            (KeyboardKey::NumpadEnter, 0x1c, true),
            (KeyboardKey::ArrowLeft, 0x4b, true),
            (KeyboardKey::Numpad4, 0x4b, false),
            (KeyboardKey::PrintScreen, 0x37, true),
        ] {
            let event = unsafe { keyboard_input(key, true).Anonymous.ki };
            assert_eq!(event.wVk, 0);
            assert_eq!(event.wScan, scan);
            assert_eq!(event.dwFlags & KEYEVENTF_EXTENDEDKEY != 0, extended);
        }
        let pause = unsafe { keyboard_input(KeyboardKey::Pause, true).Anonymous.ki };
        assert_eq!((pause.wVk, pause.wScan, pause.dwFlags), (VK_PAUSE, 0, 0));
        let mut output = KeyboardOutput::default();
        // 空状态与重复释放不需要任何系统输入。
        output.sync(KeyboardState::default()).unwrap();
        output.release().unwrap();
        assert!(output.held == KeyboardState::default());
    }

    #[test]
    fn mouse_events_encode_buttons_and_signed_wheel_steps_without_release_ticks() {
        for (action, down, up, data) in [
            (
                MouseAction::Left,
                MOUSEEVENTF_LEFTDOWN,
                MOUSEEVENTF_LEFTUP,
                0,
            ),
            (
                MouseAction::Right,
                MOUSEEVENTF_RIGHTDOWN,
                MOUSEEVENTF_RIGHTUP,
                0,
            ),
            (
                MouseAction::Middle,
                MOUSEEVENTF_MIDDLEDOWN,
                MOUSEEVENTF_MIDDLEUP,
                0,
            ),
            (
                MouseAction::X1,
                MOUSEEVENTF_XDOWN,
                MOUSEEVENTF_XUP,
                u32::from(XBUTTON1),
            ),
            (
                MouseAction::X2,
                MOUSEEVENTF_XDOWN,
                MOUSEEVENTF_XUP,
                u32::from(XBUTTON2),
            ),
        ] {
            for (pressed, expected) in [(true, down), (false, up)] {
                let event = mouse_input(action, pressed).unwrap();
                assert_eq!(event.r#type, INPUT_MOUSE);
                let event = unsafe { event.Anonymous.mi };
                assert_eq!((event.dwFlags, event.mouseData), (expected, data));
                assert_eq!((event.dx, event.dy, event.time), (0, 0, 0));
                assert_eq!(event.dwExtraInfo, INPUT_TAG);
            }
        }
        let mut output = MouseOutput::default();
        for (action, flags, delta) in [
            (MouseAction::WheelUp, MOUSEEVENTF_WHEEL, 120),
            (MouseAction::WheelDown, MOUSEEVENTF_WHEEL, -120),
            (MouseAction::WheelLeft, MOUSEEVENTF_HWHEEL, -120),
            (MouseAction::WheelRight, MOUSEEVENTF_HWHEEL, 120),
        ] {
            let event = mouse_input(action, true).unwrap();
            let event = unsafe { event.Anonymous.mi };
            assert_eq!((event.dwFlags, event.mouseData as i32), (flags, delta));
            assert!(mouse_input(action, false).is_none());
            output.held.set(action, true);
        }
        // 释放轮状态和重复空同步不会发送任何系统输入。
        output.sync(output.held).unwrap();
        output.release().unwrap();
        output.release().unwrap();
        assert_eq!(output.held, MouseState::default());
    }
}
