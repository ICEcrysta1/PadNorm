//! 界面模块与应用窗口入口。

mod dialog;
mod display;
mod messages;
mod pages;
mod task;
mod theme;
mod titlebar;
mod window;

pub(crate) use display::Display;
pub(crate) use display::Screen;
pub(crate) use window::Shutdown;
pub(crate) use window::run;
