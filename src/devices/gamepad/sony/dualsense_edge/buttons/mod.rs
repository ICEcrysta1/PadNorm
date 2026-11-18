//! Edge的23键能力声明；复用标准按键，另有两颗Fn与两颗背键。

pub use super::super::dualsense::buttons::{dpad, face, shoulder, stick, system};
pub mod edge;

use crate::mapping::GamepadButton;

pub(crate) const ALL: &[GamepadButton] = &GamepadButton::ALL;
