#![expect(
    clippy::definition_in_module_root,
    reason = "资源分类入口集中声明嵌入资源"
)]

pub(crate) const SWITCH_BUTTON_B: &str = include_str!("Vector/switch_button_b.svg");
pub(crate) const SWITCH_BUTTON_A: &str = include_str!("Vector/switch_button_a.svg");
pub(crate) const SWITCH_BUTTON_Y: &str = include_str!("Vector/switch_button_y.svg");
pub(crate) const SWITCH_BUTTON_X: &str = include_str!("Vector/switch_button_x.svg");
pub(crate) const SWITCH_DPAD_UP: &str = include_str!("Vector/switch_dpad_up.svg");
pub(crate) const SWITCH_DPAD_RIGHT: &str = include_str!("Vector/switch_dpad_right.svg");
pub(crate) const SWITCH_DPAD_DOWN: &str = include_str!("Vector/switch_dpad_down.svg");
pub(crate) const SWITCH_DPAD_LEFT: &str = include_str!("Vector/switch_dpad_left.svg");
pub(crate) const SWITCH_BUTTON_L: &str = include_str!("Vector/switch_button_l.svg");
pub(crate) const SWITCH_BUTTON_R: &str = include_str!("Vector/switch_button_r.svg");
pub(crate) const SWITCH_BUTTON_ZL: &str = include_str!("Vector/switch_button_zl.svg");
pub(crate) const SWITCH_BUTTON_ZR: &str = include_str!("Vector/switch_button_zr.svg");
pub(crate) const SWITCH_STICK_SIDE_L: &str = include_str!("Vector/switch_stick_side_l.svg");
pub(crate) const SWITCH_STICK_SIDE_R: &str = include_str!("Vector/switch_stick_side_r.svg");
pub(crate) const SWITCH_STICK_TOP_L: &str = include_str!("Vector/switch_stick_top_l.svg");
pub(crate) const SWITCH_STICK_TOP_R: &str = include_str!("Vector/switch_stick_top_r.svg");
pub(crate) const SWITCH_BUTTON_MINUS: &str = include_str!("Vector/switch_button_minus.svg");
pub(crate) const SWITCH_BUTTON_PLUS: &str = include_str!("Vector/switch_button_plus.svg");
pub(crate) const SWITCH_BUTTON_HOME: &str = include_str!("Vector/switch_button_home.svg");
// 素材包用 sync 命名了截图键的方框圆环图标。
pub(crate) const SWITCH_BUTTON_CAPTURE: &str = include_str!("Vector/switch_button_sync.svg");
pub(crate) const SWITCH_BUTTON_C: &str = include_str!("Vector/switch_button_c.svg");
pub(crate) const SWITCH_BUTTON_GL: &str = include_str!("Vector/switch_button_gl.svg");
pub(crate) const SWITCH_BUTTON_GR: &str = include_str!("Vector/switch_button_gr.svg");
