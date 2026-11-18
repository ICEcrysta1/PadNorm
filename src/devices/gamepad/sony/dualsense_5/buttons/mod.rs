//! 标准 DualSense 的19键能力声明与共用按键实现导出。

pub use super::super::dualsense::buttons::{dpad, face, shoulder, stick, system};

use crate::mapping::GamepadButton;

pub(crate) const ALL: &[GamepadButton] = GamepadButton::ALL
    .split_at(GamepadButton::LeftFunction.index())
    .0;
