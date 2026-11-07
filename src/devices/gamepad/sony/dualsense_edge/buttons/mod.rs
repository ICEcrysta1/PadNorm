//! Edge的23键能力声明；复用标准按键，另有两颗Fn与两颗背键。

pub use super::super::dualsense::buttons::{dpad, face, shoulder, stick, system};
pub mod edge;

use crate::mapping::dualsense::Button;

pub(crate) const ALL: [Button; 23] = [
    Button::Cross,
    Button::Circle,
    Button::Square,
    Button::Triangle,
    Button::DpadUp,
    Button::DpadRight,
    Button::DpadDown,
    Button::DpadLeft,
    Button::L1,
    Button::R1,
    Button::L2,
    Button::R2,
    Button::L3,
    Button::R3,
    Button::Create,
    Button::Options,
    Button::Ps,
    Button::Microphone,
    Button::TouchpadClick,
    Button::LeftFn,
    Button::RightFn,
    Button::LeftBack,
    Button::RightBack,
];
