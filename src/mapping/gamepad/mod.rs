//! 手柄抽象输入、映射与原生协议边界。

pub(crate) mod controls;
pub(crate) mod device;
#[cfg(windows)]
pub(crate) mod discovery;
#[cfg(any(windows, test))]
pub(crate) mod inputs;
mod mapper;
pub(crate) mod outputs;
mod target;

#[cfg(windows)]
pub use device::run_guardian_if_requested;
#[cfg(windows)]
pub(crate) use device::{Command, DeviceStatus, Phase, Status, run};

pub(crate) use controls::{
    NumberParameter,
    axes::{Curve, StickConfig, TriggerConfig, TriggerOutput},
    buttons::ButtonBinding,
    touchpad::{TouchpadAction, TouchpadSide},
};
pub(crate) use mapper::{GamepadOutput, Input, Mapper, RawInput};
pub(super) use mapper::{SOURCE_COUNT, Sources};
pub(crate) use target::{GamepadButton, Target};
