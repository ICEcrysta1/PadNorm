//! 键盘和鼠标共用的状态同步及事件错误。

use std::fmt;
use std::io;

use padnorm_message::Text;
use padnorm_message::ToText;
use padnorm_message::message;
use padnorm_platform::input::SubmitError as NativeError;

use crate::mapping::keyboard::Key;
use crate::mapping::mouse::Action;

/// 先释放旧输出，再按下新输出。只记录已成功提交的边沿。
pub(in crate::mapping) fn sync_buttons<State: PartialEq, Button: Copy>(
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
pub(crate) enum OutputError {
    Failed(InputAction, io::Error),
    Rejected(InputAction),
}

impl ToText for InputAction {
    fn to_text(&self) -> Text {
        match self {
            Self::Keyboard(key, pressed) => {
                let action = if *pressed {
                    message::err_input_press()
                } else {
                    message::err_input_release()
                };
                message::err_input_keyboard(key, &action)
            }
            Self::Mouse(action, pressed) => {
                let verb = if *pressed {
                    message::err_input_output()
                } else {
                    message::err_input_release()
                };
                message::err_input_mouse(action, &verb)
            }
        }
    }
}

impl ToText for OutputError {
    fn to_text(&self) -> Text {
        match self {
            Self::Failed(context, error) => message::err_input_send_failed(
                context,
                &crate::integrations::errors::to_text(error),
            ),
            Self::Rejected(context) => message::err_input_rejected(context),
        }
    }
}

impl fmt::Display for OutputError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.to_text().fmt(formatter)
    }
}

impl std::error::Error for OutputError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Failed(_, error) => Some(error),
            Self::Rejected(..) => None,
        }
    }
}

impl InputAction {
    pub(in crate::mapping) fn send_error(self, error: NativeError) -> io::Error {
        match error {
            NativeError::Failed(error) => {
                io::Error::new(error.kind(), OutputError::Failed(self, error))
            }
            NativeError::Rejected => io::Error::other(OutputError::Rejected(self)),
        }
    }
}
