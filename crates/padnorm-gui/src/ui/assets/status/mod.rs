#![expect(
    clippy::definition_in_module_root,
    reason = "资源分类入口集中声明嵌入资源"
)]

pub(crate) const BATTERY: &str = include_str!("Vector/battery.svg");
pub(crate) const BATTERY_UNKNOWN: &[u8] = concat!(
    r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">"#,
    include_str!("Vector/battery.svg"),
    r##"<path d="M8 15l5 -6" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round"/></svg>"##,
)
.as_bytes();
pub(crate) const CIRCLE_CHECK: &[u8] = include_bytes!("Vector/circle-check.svg");
pub(crate) const CIRCLE_DOT: &[u8] = include_bytes!("Vector/circle-dot.svg");
pub(crate) const CIRCLE_X: &[u8] = include_bytes!("Vector/circle-x.svg");
pub(crate) const INFO: &[u8] = include_bytes!("Vector/info.svg");
pub(crate) const SHIELD_ALERT: &[u8] = include_bytes!("Vector/shield-alert.svg");
pub(crate) const SHIELD_CHECK: &[u8] = include_bytes!("Vector/shield-check.svg");
