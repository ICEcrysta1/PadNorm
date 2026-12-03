//! 鼠标期望状态的同步与释放。

use std::io;

use padnorm_message::message;
use padnorm_platform::input;

use super::super::Action as MouseAction;
use super::super::State as MouseState;
use crate::integrations::output::Output;
use crate::mapping::injection::InputAction;
use crate::mapping::injection::sync_buttons;

pub(crate) struct MouseOutput {
    held: MouseState,
    output: Output,
}

impl MouseOutput {
    pub(crate) fn new(output: Output) -> Self {
        Self {
            held: MouseState::default(),
            output,
        }
    }

    pub(crate) fn sync(&mut self, desired: MouseState) -> io::Result<()> {
        sync_buttons(
            &mut self.held,
            desired,
            MouseAction::ALL,
            false,
            |state, action| state.pressed(action),
            MouseState::set,
            |action, pressed| {
                let native = match action {
                    MouseAction::Left => input::MouseAction::Left,
                    MouseAction::Right => input::MouseAction::Right,
                    MouseAction::Middle => input::MouseAction::Middle,
                    MouseAction::X1 => input::MouseAction::X1,
                    MouseAction::X2 => input::MouseAction::X2,
                    MouseAction::WheelUp => input::MouseAction::WheelUp,
                    MouseAction::WheelDown => input::MouseAction::WheelDown,
                    MouseAction::WheelLeft => input::MouseAction::WheelLeft,
                    MouseAction::WheelRight => input::MouseAction::WheelRight,
                };
                input::mouse(native, pressed)
                    .map_err(|error| InputAction::Mouse(action, pressed).send_error(error))
            },
        )
    }

    pub(crate) fn release(&mut self) -> io::Result<()> {
        self.sync(MouseState::default())
    }
}

impl Drop for MouseOutput {
    fn drop(&mut self) {
        if let Err(error) = self.release() {
            self.output.diagnostic(message::err_input_mouse_release(
                &crate::integrations::errors::to_text(&error),
            ));
        }
    }
}

#[cfg(test)]
#[path = "../../../../tests/src/mapping/mouse/outputs/native_test.rs"]
mod tests;
