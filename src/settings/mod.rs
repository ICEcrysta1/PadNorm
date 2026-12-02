//! 全局设置与映射配置的模型、校验及合并。

mod configuration;
pub(crate) mod profile;

pub(crate) use configuration::ControllerState;
pub use configuration::DeviceProfiles;
#[cfg(any(padnorm_desktop, test))]
pub(crate) use configuration::MIN_LEFT_WIDTH;
#[cfg(any(padnorm_desktop, test))]
pub(crate) use configuration::MIN_MAIN_WIDTH;
#[cfg(any(padnorm_desktop, test))]
pub(crate) use configuration::MIN_RIGHT_WIDTH;
pub(crate) use configuration::PreferenceChanges;
pub use configuration::Settings;
pub use configuration::WindowLayout;
pub(crate) use configuration::apply_draft_diff;
pub(crate) use configuration::is_default_profile;
#[cfg(padnorm_desktop)]
pub(crate) use configuration::language;
#[cfg(padnorm_desktop)]
pub(crate) use configuration::set_language;
#[cfg(padnorm_desktop)]
pub(crate) use configuration::subscribe_language;
pub use configuration::system_language;
pub use padnorm_message::Language;
