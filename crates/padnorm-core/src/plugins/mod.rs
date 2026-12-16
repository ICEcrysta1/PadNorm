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

#[cfg(padnorm_desktop)]
pub use manager::install;
#[cfg(padnorm_desktop)]
pub use manager::install_online;
#[cfg(padnorm_desktop)]
pub use manager::save_configuration;
#[cfg(padnorm_desktop)]
pub use manager::set_enabled;
#[cfg(padnorm_desktop)]
pub use manager::uninstall;
pub use manifest::PluginCapabilities;
pub(crate) use manifest::validate_item_ref;
pub(crate) use preferences::repair_config_values;
pub(crate) use protocol::PluginInput;
pub use registry::ButtonTarget;
pub use registry::Diagnostic;
pub use registry::DiagnosticLevel;
pub use registry::PluginEntry;
pub use registry::PluginItemRef;
pub use registry::PluginSource;
pub use registry::Registry;
pub use registry::StickTarget;
pub use registry::TriggerTarget;
#[cfg(padnorm_desktop)]
pub(crate) use registry::directory;
#[cfg(padnorm_desktop)]
pub(crate) use registry::publish;
#[cfg(padnorm_desktop)]
pub(crate) use registry::publish_current;
pub use registry::registry;
#[cfg(padnorm_desktop)]
pub(crate) use registry::registry_version;
#[cfg(padnorm_desktop)]
pub use runtime::PluginPhase;
#[cfg(padnorm_desktop)]
pub use runtime::ThemeSession;
#[cfg(padnorm_desktop)]
pub use runtime::load_theme;
#[cfg(padnorm_desktop)]
pub(crate) use worker::run_if_requested;
