//! 界面模块与应用窗口入口。

mod dialog;
mod pages;
mod task;
mod theme;
mod titlebar;
mod window;

pub(crate) use window::Shutdown;
pub(crate) use window::run;
