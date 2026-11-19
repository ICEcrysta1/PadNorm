//! 鼠标映射状态到 Win32 事件的提交与释放。

use std::io;
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
        MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
        MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, MOUSEINPUT,
    },
    WindowsAndMessaging::{WHEEL_DELTA, XBUTTON1, XBUTTON2},
};

use super::{Action as MouseAction, State as MouseState};
use crate::mapping::send_input::{INPUT_TAG, send_input};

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

impl Drop for MouseOutput {
    fn drop(&mut self) {
        if let Err(error) = self.release() {
            eprintln!("{}", i18n!(err_input_mouse_release, error = error));
        }
    }
}

#[cfg(test)]
#[path = "../../../../tests/src/mapping/mouse/outputs/mod_test.rs"]
mod tests;
