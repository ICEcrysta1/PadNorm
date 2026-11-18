//! 统一嵌入导航、操作和状态图标。

pub(super) const ARROW_DOWN_WIDE_NARROW: &[u8] =
    include_bytes!("navigation/arrow-down-wide-narrow.svg");
pub(super) const ELLIPSIS: &[u8] = include_bytes!("navigation/ellipsis.svg");
pub(super) const FILE: &[u8] = include_bytes!("navigation/file.svg");
pub(super) const GAMEPAD: &[u8] = include_bytes!("navigation/gamepad.svg");
pub(super) const LAYERS: &[u8] = include_bytes!("navigation/layers.svg");
// 映射目标的插件图标需要以文本形式按主题改色。
pub(super) const PLUGIN: &str = include_str!("navigation/plugin.svg");
pub(super) const SETTINGS: &[u8] = include_bytes!("navigation/settings.svg");
pub(super) const SLIDERS_HORIZONTAL: &[u8] = include_bytes!("navigation/sliders-horizontal.svg");
pub(super) const TRIANGLE_DOWN: &[u8] = include_bytes!("navigation/triangle-down.svg");

pub(super) const CHECK: &[u8] = include_bytes!("action/check.svg");
pub(super) const COPY: &[u8] = include_bytes!("action/copy.svg");
pub(super) const DOWNLOAD: &[u8] = include_bytes!("action/download.svg");
pub(super) const PENCIL: &[u8] = include_bytes!("action/pencil.svg");
pub(super) const PLUS: &[u8] = include_bytes!("action/plus.svg");
pub(super) const REFRESH_CW: &[u8] = include_bytes!("action/refresh-cw.svg");
pub(super) const ROTATE_CCW: &[u8] = include_bytes!("action/rotate-ccw.svg");
pub(super) const TRASH: &[u8] = include_bytes!("action/trash.svg");
pub(super) const X: &[u8] = include_bytes!("action/x.svg");

pub(super) const CIRCLE_CHECK: &[u8] = include_bytes!("status/circle-check.svg");
pub(super) const CIRCLE_DOT: &[u8] = include_bytes!("status/circle-dot.svg");
pub(super) const CIRCLE_X: &[u8] = include_bytes!("status/circle-x.svg");
pub(super) const INFO: &[u8] = include_bytes!("status/info.svg");
pub(super) const SHIELD_ALERT: &[u8] = include_bytes!("status/shield-alert.svg");
pub(super) const SHIELD_CHECK: &[u8] = include_bytes!("status/shield-check.svg");
