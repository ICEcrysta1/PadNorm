//! 界面模块与应用窗口入口。

mod dialog;
mod display;
mod messages;
mod pages;
mod task;
mod theme;
mod titlebar;
mod window;

#[cfg(test)]
pub(crate) use display::Display;
pub use display::launch;
