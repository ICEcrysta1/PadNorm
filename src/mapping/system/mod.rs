//! 软件系统按键与跨层按压捕获的模块入口。

mod shift;

pub(crate) use shift::Button;
pub(super) use shift::State;
