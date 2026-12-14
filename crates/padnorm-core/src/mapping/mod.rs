//! 抽象映射入口与键鼠共享的系统输出。

pub mod gamepad;
#[cfg(padnorm_desktop)]
pub(crate) mod injection;
pub(crate) mod keyboard;
pub(crate) mod mouse;
pub(crate) mod system;
mod validation;

pub use gamepad::ButtonBinding;
pub use gamepad::Curve;
pub use gamepad::GamepadButton;
pub(crate) use gamepad::GamepadOutput;
pub(crate) use gamepad::Mapper;
pub use gamepad::NumberParameter;
pub use gamepad::StickConfig;
pub use gamepad::Target;
pub use gamepad::TouchpadAction;
pub use gamepad::TouchpadId;
pub use gamepad::TouchpadRegion;
pub use gamepad::TouchpadSide;
pub use gamepad::Touchpads;
pub use gamepad::TriggerConfig;
pub use gamepad::TriggerOutput;
pub use keyboard::Key as KeyboardKey;
pub use mouse::Action as MouseAction;
pub use system::Button as SystemButton;
pub(crate) use validation::ValidationError;
