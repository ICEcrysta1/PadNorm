#![expect(
    clippy::definition_in_module_root,
    reason = "资源分类入口集中声明嵌入资源"
)]

pub(crate) const ARROW_DOWN_WIDE_NARROW: &[u8] =
    include_bytes!("Vector/arrow-down-wide-narrow.svg");
pub(crate) const ELLIPSIS: &[u8] = include_bytes!("Vector/ellipsis.svg");
pub(crate) const FILE: &[u8] = include_bytes!("Vector/file.svg");
pub(crate) const GAMEPAD: &[u8] = include_bytes!("Vector/gamepad.svg");
pub(crate) const LAYERS: &[u8] = include_bytes!("Vector/layers.svg");
// 映射目标的插件图标需要以文本形式按主题改色。
pub(crate) const PLUGIN: &str = include_str!("Vector/plugin.svg");
pub(crate) const SETTINGS: &[u8] = include_bytes!("Vector/settings.svg");
pub(crate) const SLIDERS_HORIZONTAL: &[u8] = include_bytes!("Vector/sliders-horizontal.svg");
pub(crate) const TRIANGLE_DOWN: &[u8] = include_bytes!("Vector/triangle-down.svg");
