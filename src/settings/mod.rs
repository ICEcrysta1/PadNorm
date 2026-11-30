//! 全局设置、设备配置目录及相关文件操作。

pub(crate) mod catalog;
mod configuration;
pub(crate) mod export;
pub(crate) mod file;
pub(crate) mod import;
pub(crate) mod profile;
mod store;

pub use crate::i18n::Language;
pub(crate) use configuration::ControllerState;
pub use configuration::DeviceProfiles;
#[cfg(windows)]
pub(crate) use configuration::MIN_LEFT_WIDTH;
#[cfg(windows)]
pub(crate) use configuration::MIN_MAIN_WIDTH;
#[cfg(windows)]
pub(crate) use configuration::MIN_RIGHT_WIDTH;
pub(crate) use configuration::PreferenceChanges;
pub use configuration::Settings;
pub use configuration::WindowLayout;
pub(crate) use configuration::apply_draft_diff;
pub(crate) use configuration::is_default_profile;
pub(crate) use store::directory;
