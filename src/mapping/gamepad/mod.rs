//! 手柄抽象输入、映射与原生协议边界。

pub(crate) mod controls;
pub(crate) mod device;
#[cfg(windows)]
pub(crate) mod discovery;
pub(crate) mod inputs;
mod mapper;
pub(crate) mod outputs;
mod target;

#[cfg(windows)]
pub(crate) use device::Battery;
#[cfg(windows)]
pub(crate) use device::Command;
#[cfg(windows)]
pub(crate) use device::DeviceError;
#[cfg(windows)]
pub(crate) use device::DeviceStatus;
#[cfg(windows)]
pub(crate) use device::DeviceUpdate;
#[cfg(windows)]
pub(crate) use device::Phase;
#[cfg(windows)]
pub(crate) use device::StatusUpdate;
#[cfg(windows)]
pub(crate) use device::run;
#[cfg(windows)]
pub use device::run_guardian_if_requested;

pub(crate) use controls::NumberParameter;
pub(crate) use controls::axes::AxisConfig;
pub(crate) use controls::axes::Curve;
pub(crate) use controls::axes::StickConfig;
pub(crate) use controls::axes::TriggerConfig;
pub(crate) use controls::axes::TriggerOutput;
pub(crate) use controls::buttons::ButtonBinding;
pub(crate) use controls::touchpad::TouchpadAction;
pub(crate) use controls::touchpad::TouchpadSide;
pub(crate) use inputs::Input;
#[cfg(test)]
pub(crate) use inputs::RawInput;
pub(crate) use mapper::GamepadOutput;
pub(crate) use mapper::Mapper;
pub(crate) use padnorm_plugin_api::Axis;
pub(crate) use padnorm_plugin_api::AxisInput;
pub(crate) use padnorm_plugin_api::AxisKind;
pub(crate) use target::GamepadButton;
pub(crate) use target::PressSource;
pub(super) use target::PressTable;
pub(crate) use target::Target;
