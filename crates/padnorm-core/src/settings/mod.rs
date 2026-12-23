//! 全局设置与映射配置的模型、校验及合并。

mod configuration;
pub mod profile;

pub(crate) use configuration::ControllerState;
pub use configuration::DeviceProfiles;
pub use configuration::PreferenceChanges;
pub use configuration::Settings;
pub(crate) use configuration::apply_draft_diff;
pub use configuration::is_default_profile;
#[cfg(padnorm_desktop)]
pub(crate) use configuration::language;
pub(crate) use configuration::merge_checked;
pub use configuration::profile_stem;
#[cfg(padnorm_desktop)]
pub(crate) use configuration::set_language;
#[cfg(padnorm_desktop)]
pub(crate) use configuration::subscribe_language;
pub use configuration::system_language;
pub use padnorm_message::Language;
