//! Windows 原生键盘和鼠标事件的编码与提交。

use std::io;
use std::mem::size_of;

use windows_sys::Win32::Foundation::SetLastError;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::INPUT;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::INPUT_0;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::INPUT_KEYBOARD;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::INPUT_MOUSE;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::KEYBDINPUT;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::KEYEVENTF_EXTENDEDKEY;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::KEYEVENTF_KEYUP;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::KEYEVENTF_SCANCODE;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::MOUSEEVENTF_HWHEEL;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::MOUSEEVENTF_LEFTDOWN;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::MOUSEEVENTF_LEFTUP;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::MOUSEEVENTF_MIDDLEDOWN;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::MOUSEEVENTF_MIDDLEUP;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::MOUSEEVENTF_RIGHTDOWN;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::MOUSEEVENTF_RIGHTUP;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::MOUSEEVENTF_WHEEL;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::MOUSEEVENTF_XDOWN;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::MOUSEEVENTF_XUP;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::MOUSEINPUT;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SendInput;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_PAUSE;
use windows_sys::Win32::UI::WindowsAndMessaging::WHEEL_DELTA;
use windows_sys::Win32::UI::WindowsAndMessaging::XBUTTON1;
use windows_sys::Win32::UI::WindowsAndMessaging::XBUTTON2;

/// 供诊断进程识别 PadNorm 注入的事件。
const INPUT_TAG: usize = 0x504e_4b42;

#[derive(Clone, Copy)]
pub enum MouseAction {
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

#[derive(Debug)]
pub enum SubmitError {
    Failed(io::Error),
    Rejected,
}

/// Windows 的 SendInput 直接提交事件，无需提前创建输入设备。
pub fn prepare() {}

/// 提交物理键边沿，键名使用应用映射的固定标识。
pub fn keyboard(key: &str, pressed: bool) -> Result<(), SubmitError> {
    let input = keyboard_input(key, pressed).ok_or_else(|| {
        SubmitError::Failed(io::Error::new(io::ErrorKind::InvalidInput, "未知键名"))
    })?;
    send_input(&input)
}

/// 提交鼠标边沿。滚轮松开无须发送事件。
pub fn mouse(action: MouseAction, pressed: bool) -> Result<(), SubmitError> {
    mouse_input(action, pressed).map_or(Ok(()), |input| send_input(&input))
}

fn keyboard_input(key: &str, pressed: bool) -> Option<INPUT> {
    // Windows Scan 1 物理键位置；E0 前缀单独转为扩展标记，不能直接放入 wScan。
    let scan = match key {
        "ControlLeft" => 0x1d,
        "ControlRight" => 0xe01d,
        "ShiftLeft" => 0x2a,
        "ShiftRight" => 0x36,
        "AltLeft" => 0x38,
        "AltRight" => 0xe038,
        "MetaLeft" => 0xe05b,
        "MetaRight" => 0xe05c,
        "A" => 0x1e,
        "B" => 0x30,
        "C" => 0x2e,
        "D" => 0x20,
        "E" => 0x12,
        "F" => 0x21,
        "G" => 0x22,
        "H" => 0x23,
        "I" => 0x17,
        "J" => 0x24,
        "K" => 0x25,
        "L" => 0x26,
        "M" => 0x32,
        "N" => 0x31,
        "O" => 0x18,
        "P" => 0x19,
        "Q" => 0x10,
        "R" => 0x13,
        "S" => 0x1f,
        "T" => 0x14,
        "U" => 0x16,
        "V" => 0x2f,
        "W" => 0x11,
        "X" => 0x2d,
        "Y" => 0x15,
        "Z" => 0x2c,
        "Digit0" => 0x0b,
        "Digit1" => 0x02,
        "Digit2" => 0x03,
        "Digit3" => 0x04,
        "Digit4" => 0x05,
        "Digit5" => 0x06,
        "Digit6" => 0x07,
        "Digit7" => 0x08,
        "Digit8" => 0x09,
        "Digit9" => 0x0a,
        "Escape" => 0x01,
        "F1" => 0x3b,
        "F2" => 0x3c,
        "F3" => 0x3d,
        "F4" => 0x3e,
        "F5" => 0x3f,
        "F6" => 0x40,
        "F7" => 0x41,
        "F8" => 0x42,
        "F9" => 0x43,
        "F10" => 0x44,
        "F11" => 0x57,
        "F12" => 0x58,
        "F13" => 0x64,
        "F14" => 0x65,
        "F15" => 0x66,
        "F16" => 0x67,
        "F17" => 0x68,
        "F18" => 0x69,
        "F19" => 0x6a,
        "F20" => 0x6b,
        "F21" => 0x6c,
        "F22" => 0x6d,
        "F23" => 0x6e,
        "F24" => 0x76,
        "PrintScreen" => 0xe037,
        "ScrollLock" => 0x46,
        // Pause 使用 E1 序列，不能套用 E0 标记；通过虚拟键交由 Windows 编码。
        "Pause" => 0,
        "Backquote" => 0x29,
        "Minus" => 0x0c,
        "Equal" => 0x0d,
        "Backspace" => 0x0e,
        "Tab" => 0x0f,
        "BracketLeft" => 0x1a,
        "BracketRight" => 0x1b,
        "Backslash" => 0x2b,
        "CapsLock" => 0x3a,
        "Semicolon" => 0x27,
        "Quote" => 0x28,
        "Enter" => 0x1c,
        "Comma" => 0x33,
        "Period" => 0x34,
        "Slash" => 0x35,
        "Space" => 0x39,
        "ContextMenu" => 0xe05d,
        "Insert" => 0xe052,
        "Delete" => 0xe053,
        "Home" => 0xe047,
        "End" => 0xe04f,
        "PageUp" => 0xe049,
        "PageDown" => 0xe051,
        "ArrowUp" => 0xe048,
        "ArrowDown" => 0xe050,
        "ArrowLeft" => 0xe04b,
        "ArrowRight" => 0xe04d,
        "NumLock" => 0x45,
        "Numpad0" => 0x52,
        "Numpad1" => 0x4f,
        "Numpad2" => 0x50,
        "Numpad3" => 0x51,
        "Numpad4" => 0x4b,
        "Numpad5" => 0x4c,
        "Numpad6" => 0x4d,
        "Numpad7" => 0x47,
        "Numpad8" => 0x48,
        "Numpad9" => 0x49,
        "NumpadDivide" => 0xe035,
        "NumpadMultiply" => 0x37,
        "NumpadSubtract" => 0x4a,
        "NumpadAdd" => 0x4e,
        "NumpadEnter" => 0xe01c,
        "NumpadDecimal" => 0x53,
        "IntlBackslash" => 0x56,
        "VolumeMute" => 0xe020,
        "VolumeDown" => 0xe02e,
        "VolumeUp" => 0xe030,
        "MediaPlayPause" => 0xe022,
        "MediaStop" => 0xe024,
        "MediaTrackNext" => 0xe019,
        "MediaTrackPrevious" => 0xe010,
        _ => return None,
    };
    let flags = if key == "Pause" {
        0
    } else {
        KEYEVENTF_SCANCODE
            | if scan & 0xff00 == 0xe000 {
                KEYEVENTF_EXTENDEDKEY
            } else {
                0
            }
    };
    Some(INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: if key == "Pause" { VK_PAUSE } else { 0 },
                wScan: scan & 0xff,
                dwFlags: flags | if pressed { 0 } else { KEYEVENTF_KEYUP },
                time: 0,
                dwExtraInfo: INPUT_TAG,
            },
        },
    })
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

#[expect(
    clippy::disallowed_methods,
    reason = "键鼠共用的原生提交入口，统一解析返回值和系统错误"
)]
fn send_input(input: &INPUT) -> Result<(), SubmitError> {
    let sent = unsafe {
        SetLastError(0);
        SendInput(1, input, size_of::<INPUT>() as i32)
    };
    if sent == 1 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    Err(if error.raw_os_error().is_some_and(|code| code != 0) {
        SubmitError::Failed(error)
    } else {
        SubmitError::Rejected
    })
}

#[cfg(test)]
#[path = "../tests/src/input_test.rs"]
mod tests;
