//! 键盘和鼠标共用的 Win32 事件发送及错误处理。

use std::io;
use std::mem::size_of;

use windows_sys::Win32::Foundation::SetLastError;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::INPUT;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SendInput;

use super::keyboard::Key;
use super::mouse::Action;

/// 便于诊断进程仅识别 PadNorm 注入的键鼠事件。
pub(crate) const INPUT_TAG: usize = 0x504e_4b42;

/// 先释放旧输出，再按下新输出。只记录已成功提交的边沿。
pub(super) fn sync_buttons<State: PartialEq, Button: Copy>(
    held: &mut State,
    desired: State,
    buttons: &[Button],
    reverse_release: bool,
    is_pressed: impl Fn(&State, Button) -> bool,
    set: impl Fn(&mut State, Button, bool),
    mut submit: impl FnMut(Button, bool) -> io::Result<()>,
) -> io::Result<()> {
    if *held == desired {
        return Ok(());
    }
    for pressed in [false, true] {
        let mut failure = None;
        for index in 0..buttons.len() {
            let button = buttons[if !pressed && reverse_release {
                buttons.len() - 1 - index
            } else {
                index
            }];
            if is_pressed(&desired, button) != pressed || is_pressed(held, button) == pressed {
                continue;
            }
            match submit(button, pressed) {
                Ok(()) => set(held, button, pressed),
                // 按下失败立即停止，避免修饰键失败后继续按下普通键。
                Err(error) if pressed => return Err(error),
                // 释放失败仍尝试释放其余键，失败的键留给下次重试。
                Err(error) => {
                    failure.get_or_insert(error);
                }
            }
        }
        if let Some(error) = failure {
            return Err(error);
        }
    }
    Ok(())
}

#[derive(Debug)]
pub(crate) enum InputAction {
    Keyboard(Key, bool),
    Mouse(Action, bool),
}

#[derive(Debug)]
pub(crate) enum SendInputError {
    Failed(InputAction, io::Error),
    Rejected(InputAction, u32),
}

impl std::error::Error for SendInputError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Failed(_, error) => Some(error),
            Self::Rejected(..) => None,
        }
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "键鼠共用的原生提交入口，统一解析返回值和系统错误"
)]
pub(super) fn send_input(input: &INPUT, action: InputAction) -> io::Result<()> {
    let sent = unsafe {
        SetLastError(0);
        SendInput(1, input, size_of::<INPUT>() as i32)
    };
    if sent == 1 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    Err(if error.raw_os_error().is_some_and(|code| code != 0) {
        io::Error::new(error.kind(), SendInputError::Failed(action, error))
    } else {
        io::Error::other(SendInputError::Rejected(action, sent))
    })
}
