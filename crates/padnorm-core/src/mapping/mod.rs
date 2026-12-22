//! 抽象映射入口与键鼠共享的系统输出。

pub mod gamepad;
pub(crate) mod keyboard;
pub(crate) mod mouse;
mod shared;
pub(crate) mod system;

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
#[cfg(padnorm_uinput)]
pub(crate) use shared::injection;
pub(crate) use shared::validation::ValidationError;
pub use system::Button as SystemButton;
