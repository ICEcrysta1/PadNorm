//! 声明式插件注册与控件枚举；协议适配由各设备所属模块实现。

mod lua;
#[cfg(windows)]
pub(crate) mod manager;
mod manifest;
mod protocol;
mod registry;
pub mod repository;
#[cfg(windows)]
pub(crate) mod runtime;
#[cfg(windows)]
mod worker;

pub(crate) use manifest::apply_config_value;
pub(crate) use protocol::PluginInput;
pub(crate) use registry::ButtonTarget;
pub use registry::PluginEntry;
pub use registry::PluginSource;
#[cfg(windows)]
pub use registry::PngIcon;
pub use registry::Registry;
pub(crate) use registry::StickTarget;
pub(crate) use registry::TriggerTarget;
#[cfg(windows)]
pub(crate) use registry::directory;
#[cfg(windows)]
pub(crate) use registry::publish;
pub use registry::registry;
#[cfg(windows)]
pub(crate) use registry::registry_snapshot;
#[cfg(windows)]
pub(crate) use registry::registry_version;
#[cfg(windows)]
pub(crate) use worker::run_if_requested;
