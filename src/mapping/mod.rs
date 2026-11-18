//! 抽象映射入口与键鼠共享的系统输出。

pub(crate) mod gamepad;
pub(crate) mod keyboard;
pub(crate) mod mouse;
pub(crate) mod system;

pub(crate) use gamepad::{
    ButtonBinding, Curve, DeviceProfile, GamepadButton, GamepadOutput, Input, Layer, Mapper,
    NumberParameter, PluginSlot, Profile, Snapshot, StickConfig, Target, TouchpadAction,
    TouchpadSide, TriggerConfig, TriggerOutput, Update, axes, watch,
};

#[cfg(windows)]
mod send_input;
