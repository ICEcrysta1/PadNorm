//! 轴、触摸板和手柄映射配置。

pub(crate) mod axes;
pub(super) mod buttons;
mod parameter;
pub(super) mod target;
pub(crate) mod touchpad;

pub use parameter::NumberParameter;
