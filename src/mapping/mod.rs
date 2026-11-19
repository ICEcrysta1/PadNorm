//! 抽象映射入口与键鼠共享的系统输出。

pub mod gamepad;
pub(crate) mod keyboard;
pub(crate) mod mouse;
pub(crate) mod system;

pub(crate) use gamepad::{
    ButtonBinding, Curve, GamepadButton, GamepadOutput, Input, Mapper, NumberParameter,
    StickConfig, Target, TouchpadAction, TouchpadSide, TriggerConfig, TriggerOutput,
};

#[cfg(windows)]
mod send_input;
