//! 鼠标目标与各输入源合并后的期望状态。

#[cfg(padnorm_desktop)]
pub(crate) mod outputs;
mod state;

pub(crate) use state::Action;
pub(crate) use state::State;
