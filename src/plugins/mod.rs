//! 声明式插件注册与控件枚举；协议适配由各设备所属模块实现。

mod lua;
#[cfg(padnorm_desktop)]
pub(crate) mod manager;
mod manifest;
mod preferences;
mod protocol;
mod registry;
pub mod repository;
#[cfg(padnorm_desktop)]
pub(crate) mod runtime;
#[cfg(padnorm_desktop)]
mod worker;

pub(crate) use manifest::apply_config_value;
pub(crate) use manifest::validate_id;
pub(crate) use protocol::PluginInput;
pub(crate) use registry::ButtonTarget;
pub use registry::Diagnostic;
pub use registry::PluginEntry;
pub use registry::PluginSource;
pub use registry::PngIcon;
pub use registry::Registry;
pub(crate) use registry::StickTarget;
pub(crate) use registry::TriggerTarget;
#[cfg(padnorm_desktop)]
pub(crate) use registry::directory;
#[cfg(padnorm_desktop)]
pub(crate) use registry::publish;
pub use registry::registry;
#[cfg(padnorm_desktop)]
pub(crate) use registry::registry_snapshot;
#[cfg(padnorm_desktop)]
pub(crate) use registry::registry_version;
#[cfg(padnorm_desktop)]
pub(crate) use worker::run_if_requested;
