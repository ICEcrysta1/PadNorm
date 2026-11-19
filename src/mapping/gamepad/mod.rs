//! 手柄抽象输入、映射与原生协议边界。

pub(crate) mod controls;
pub(crate) mod device;
#[cfg(windows)]
mod discovery;
pub(crate) mod inputs;
mod mapper;
pub(crate) mod outputs;
pub(crate) mod reports;
mod target;
#[cfg(windows)]
mod transport;

#[cfg(windows)]
pub(crate) use device::{Command, DeviceStatus, Phase, Status, run};
#[cfg(windows)]
pub use device::{DualSensePassthrough, run_guardian_if_requested};

pub(crate) use controls::{
    NumberParameter,
    axes::{Curve, StickConfig, TriggerConfig, TriggerOutput},
    buttons::ButtonBinding,
    touchpad::{TouchpadAction, TouchpadSide},
};
pub(crate) use mapper::{GamepadOutput, Input, Mapper};
pub(super) use mapper::{SOURCE_COUNT, Sources};
pub(crate) use target::{GamepadButton, Target};
