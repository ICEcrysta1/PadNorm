//! 抽象映射入口与键鼠共享的系统输出。

pub mod gamepad;
#[cfg(padnorm_desktop)]
pub(crate) mod injection;
pub(crate) mod keyboard;
pub(crate) mod mouse;
pub(crate) mod system;
mod validation;

pub(crate) use gamepad::ButtonBinding;
pub(crate) use gamepad::Curve;
pub(crate) use gamepad::GamepadButton;
pub(crate) use gamepad::GamepadOutput;
pub(crate) use gamepad::Mapper;
pub(crate) use gamepad::NumberParameter;
pub(crate) use gamepad::StickConfig;
pub(crate) use gamepad::Target;
pub(crate) use gamepad::TouchpadAction;
pub(crate) use gamepad::TouchpadSide;
pub(crate) use gamepad::TriggerConfig;
pub(crate) use gamepad::TriggerOutput;
pub(crate) use validation::TargetRole;
pub(crate) use validation::ValidationError;
