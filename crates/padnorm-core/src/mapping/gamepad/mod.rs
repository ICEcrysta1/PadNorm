//! 手柄抽象输入、映射与原生协议边界。

pub(crate) mod controls;
pub(crate) mod device;
mod mapper;
#[cfg(any(padnorm_desktop, test))]
pub(crate) mod outputs;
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
pub use controls::touchpad::TouchpadConfig;
pub use controls::touchpad::TouchpadRegionConfig;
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
#[cfg(padnorm_desktop)]
pub(crate) use device::run;
#[cfg(padnorm_desktop)]
pub(crate) use device::run_internal_task_if_requested;
pub(crate) use mapper::Mapper;
pub use padnorm_gamepad::GamepadButton;
pub(crate) use padnorm_gamepad::GamepadOutput;
pub use padnorm_gamepad::PressSource;
pub(super) use padnorm_gamepad::PressTable;
pub use padnorm_gamepad::TouchpadAction;
pub use padnorm_gamepad::TouchpadId;
pub use padnorm_gamepad::TouchpadRegion;
pub use padnorm_gamepad::TouchpadSide;
pub use padnorm_gamepad::Touchpads;
#[cfg(padnorm_desktop)]
pub use padnorm_gamepad::discovery::Battery;
pub use padnorm_gamepad::models;
pub use padnorm_plugin_api::Axis;
pub(crate) use padnorm_plugin_api::AxisInput;
pub(crate) use padnorm_plugin_api::AxisKind;
pub use target::Target;
