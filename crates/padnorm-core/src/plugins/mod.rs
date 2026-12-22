//! 插件包、已安装插件与运行时的统一入口。

mod local;
mod package;
pub(crate) mod runtime;

#[cfg(padnorm_desktop)]
pub(crate) use local::manager;
pub(crate) use local::preferences::repair_config_values;
use local::registry;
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
pub(crate) use package::manifest::validate_item_ref;
pub use package::repository;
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
pub(crate) use registry::publish_current;
pub use registry::registry;
#[cfg(padnorm_desktop)]
pub(crate) use registry::registry_version;
pub(crate) use runtime::PluginInput;
#[cfg(padnorm_desktop)]
pub use runtime::PluginPhase;
#[cfg(padnorm_desktop)]
pub use runtime::ThemeSession;
#[cfg(padnorm_desktop)]
pub use runtime::load_theme;
#[cfg(padnorm_desktop)]
pub(crate) use runtime::run_if_requested;
