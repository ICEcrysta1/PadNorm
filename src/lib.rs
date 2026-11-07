//! 应用、设备、映射与统一设置。

pub mod app;
pub mod devices;
pub mod mapping;
pub mod plugins;
pub mod settings;

#[cfg(windows)]
mod ui;
