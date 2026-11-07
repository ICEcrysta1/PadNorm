//! 标准 DualSense 的19键能力声明与共用按键实现导出。

pub use super::super::dualsense::buttons::{dpad, face, shoulder, stick, system};

use crate::mapping::dualsense::Button;

pub(crate) const ALL: [Button; 19] = [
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
];
