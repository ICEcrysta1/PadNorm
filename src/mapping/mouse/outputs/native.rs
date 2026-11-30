//! 鼠标映射状态到 Win32 事件的提交与释放。

use crate::i18n::message;
use std::io;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::INPUT;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::INPUT_0;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::INPUT_MOUSE;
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
use windows_sys::Win32::UI::WindowsAndMessaging::WHEEL_DELTA;
use windows_sys::Win32::UI::WindowsAndMessaging::XBUTTON1;
use windows_sys::Win32::UI::WindowsAndMessaging::XBUTTON2;

use super::super::Action as MouseAction;
use super::super::State as MouseState;
use crate::mapping::send_input::INPUT_TAG;
use crate::mapping::send_input::InputAction;
use crate::mapping::send_input::send_input;
use crate::mapping::send_input::sync_buttons;

#[derive(Default)]
pub(crate) struct MouseOutput {
    held: MouseState,
}

impl MouseOutput {
    pub(crate) fn sync(&mut self, desired: MouseState) -> io::Result<()> {
        sync_buttons(
            &mut self.held,
            desired,
            MouseAction::ALL,
            false,
            |state, action| state.pressed(action),
            MouseState::set,
            |action, pressed| {
                // 滚轮松开只重置上升沿。
                if let Some(input) = mouse_input(action, pressed) {
                    send_input(&input, InputAction::Mouse(action, pressed))
                } else {
                    Ok(())
                }
            },
        )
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

impl Drop for MouseOutput {
    fn drop(&mut self) {
        if let Err(error) = self.release() {
            crate::messages::diagnostic(message::err_input_mouse_release(&error));
        }
    }
}

#[cfg(test)]
#[path = "../../../../tests/src/mapping/mouse/outputs/native_test.rs"]
mod tests;
