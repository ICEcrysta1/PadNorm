//! 键盘和鼠标共用的状态同步及事件错误。

use std::io;

use padnorm_platform::input::SendInputError as NativeError;

use super::keyboard::Key;
use super::mouse::Action;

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

impl InputAction {
    pub(super) fn send_error(self, error: NativeError) -> io::Error {
        match error {
            NativeError::Failed(error) => {
                io::Error::new(error.kind(), SendInputError::Failed(self, error))
            }
            NativeError::Rejected(sent) => io::Error::other(SendInputError::Rejected(self, sent)),
        }
    }
}
