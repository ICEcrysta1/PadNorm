#![expect(
    clippy::definition_in_module_root,
    reason = "资源分类入口集中声明嵌入资源"
)]

pub(crate) const BATTERY: &str = include_str!("Vector/battery.svg");
pub(crate) const CIRCLE_CHECK: &[u8] = include_bytes!("Vector/circle-check.svg");
pub(crate) const CIRCLE_DOT: &[u8] = include_bytes!("Vector/circle-dot.svg");
pub(crate) const CIRCLE_X: &[u8] = include_bytes!("Vector/circle-x.svg");
pub(crate) const INFO: &[u8] = include_bytes!("Vector/info.svg");
pub(crate) const SHIELD_ALERT: &[u8] = include_bytes!("Vector/shield-alert.svg");
pub(crate) const SHIELD_CHECK: &[u8] = include_bytes!("Vector/shield-check.svg");
