//! 应用、设备、映射与统一设置。

#[macro_use]
#[path = "i18n/i18n.rs"]
mod i18n;

#[path = "ui/assets/mod.rs"]
mod assets;

pub mod app;
pub mod mapping;
pub mod messages;
mod paths;
pub mod plugins;
pub mod settings;

#[cfg(windows)]
mod ui;
