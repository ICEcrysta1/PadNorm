//! 鼠标目标与各输入源合并后的期望状态。

#[cfg(padnorm_uinput)]
mod native;
mod state;

#[cfg(padnorm_uinput)]
pub(crate) use native::MouseOutput;
pub use state::Action;
pub(crate) use state::State;
