//! 手柄抽象输入、映射与原生协议边界。

pub(crate) mod controls;
pub(crate) mod device;
#[cfg(padnorm_desktop)]
pub(crate) mod discovery;
pub(crate) mod inputs;
mod mapper;
pub(crate) mod outputs;
mod quantization;
mod target;

pub use controls::NumberParameter;
pub use controls::axes::AxisConfig;
pub use controls::axes::CURVE_POINT_COUNT;
pub use controls::axes::CURVE_STRENGTH;
pub use controls::axes::Curve;
pub use controls::axes::CurveParameters;
pub use controls::axes::StickConfig;
pub use controls::axes::TriggerConfig;
pub use controls::axes::TriggerOutput;
pub use controls::buttons::ButtonBinding;
pub use controls::touchpad::TouchpadAction;
pub use controls::touchpad::TouchpadConfig;
pub use controls::touchpad::TouchpadRegionConfig;
pub use controls::touchpad::TouchpadSide;
#[cfg(padnorm_desktop)]
pub use device::Battery;
#[cfg(padnorm_desktop)]
pub use device::Command;
#[cfg(padnorm_desktop)]
pub use device::DeviceError;
#[cfg(padnorm_desktop)]
pub use device::DeviceStatus;
#[cfg(padnorm_desktop)]
pub use device::DeviceUpdate;
#[cfg(padnorm_desktop)]
pub use device::Phase;
pub use device::models;
#[cfg(padnorm_desktop)]
pub(crate) use device::run;
#[cfg(padnorm_desktop)]
pub use device::run_internal_task_if_requested;
pub(crate) use inputs::Input;
#[cfg(test)]
pub(crate) use inputs::RawInput;
pub(crate) use mapper::GamepadOutput;
pub(crate) use mapper::Mapper;
pub use padnorm_plugin_api::Axis;
pub(crate) use padnorm_plugin_api::AxisInput;
pub(crate) use padnorm_plugin_api::AxisKind;
pub use target::GamepadButton;
pub use target::PressSource;
pub(super) use target::PressTable;
pub use target::Target;
