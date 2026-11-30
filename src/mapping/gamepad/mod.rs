//! 手柄抽象输入、映射与原生协议边界。

pub(crate) mod controls;
pub(crate) mod device;
#[cfg(padnorm_desktop)]
pub(crate) mod discovery;
pub(crate) mod inputs;
mod mapper;
pub(crate) mod outputs;
mod target;

pub(crate) use controls::NumberParameter;
pub(crate) use controls::axes::AxisConfig;
pub(crate) use controls::axes::Curve;
pub(crate) use controls::axes::StickConfig;
pub(crate) use controls::axes::TriggerConfig;
pub(crate) use controls::axes::TriggerOutput;
pub(crate) use controls::buttons::ButtonBinding;
pub(crate) use controls::touchpad::TouchpadAction;
pub(crate) use controls::touchpad::TouchpadSide;
#[cfg(padnorm_desktop)]
pub(crate) use device::Battery;
#[cfg(padnorm_desktop)]
pub(crate) use device::Command;
#[cfg(padnorm_desktop)]
pub(crate) use device::DeviceError;
#[cfg(padnorm_desktop)]
pub(crate) use device::DeviceStatus;
#[cfg(padnorm_desktop)]
pub(crate) use device::DeviceUpdate;
#[cfg(padnorm_desktop)]
pub(crate) use device::Phase;
#[cfg(padnorm_desktop)]
pub(crate) use device::StatusUpdate;
#[cfg(padnorm_desktop)]
pub(crate) use device::run;
#[cfg(padnorm_desktop)]
pub use device::run_internal_task_if_requested;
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
