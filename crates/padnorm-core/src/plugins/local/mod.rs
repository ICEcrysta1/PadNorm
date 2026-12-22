//! 本地插件的注册快照、偏好和安装管理。

#[cfg(padnorm_desktop)]
pub(crate) mod manager;
pub(super) mod preferences;
pub(super) mod registry;
