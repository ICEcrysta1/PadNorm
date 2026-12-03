//! 键盘期望状态的同步与释放。

use std::io;

use padnorm_message::message;
use padnorm_platform::input;

use super::super::Key as KeyboardKey;
use super::super::State as KeyboardState;
use crate::integrations::output::Output;
use crate::mapping::injection::InputAction;
use crate::mapping::injection::sync_buttons;

pub(crate) struct KeyboardOutput {
    held: KeyboardState,
    output: Output,
}

impl KeyboardOutput {
    pub(crate) fn new(output: Output) -> Self {
        Self {
            held: KeyboardState::default(),
            output,
        }
    }

    pub(crate) fn sync(&mut self, desired: KeyboardState) -> io::Result<()> {
        // 逆序释放，修饰键先按后松。
        sync_buttons(
            &mut self.held,
            desired,
            KeyboardKey::ALL,
            true,
            KeyboardState::pressed,
            KeyboardState::set,
            |key, pressed| {
                input::keyboard(key.native_name(), pressed)
                    .map_err(|error| InputAction::Keyboard(key, pressed).send_error(error))
            },
        )
    }

    pub(crate) fn release(&mut self) -> io::Result<()> {
        self.sync(KeyboardState::default())
    }
}

impl Drop for KeyboardOutput {
    fn drop(&mut self) {
        if let Err(error) = self.release() {
            self.output.diagnostic(message::err_input_keyboard_release(
                &crate::integrations::errors::to_text(&error),
            ));
        }
    }
}

#[cfg(test)]
#[path = "../../../../tests/src/mapping/keyboard/outputs/native_test.rs"]
mod tests;
