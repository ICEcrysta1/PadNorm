#![expect(
    clippy::definition_in_module_root,
    reason = "资源分类入口集中声明嵌入资源"
)]

pub(crate) const XBOX_BUTTON_A: &str = include_str!("Vector/xbox_button_a.svg");
pub(crate) const XBOX_BUTTON_B: &str = include_str!("Vector/xbox_button_b.svg");
pub(crate) const XBOX_BUTTON_X: &str = include_str!("Vector/xbox_button_x.svg");
pub(crate) const XBOX_BUTTON_Y: &str = include_str!("Vector/xbox_button_y.svg");
pub(crate) const XBOX_BUTTON_MENU: &str = include_str!("Vector/xbox_button_menu.svg");
pub(crate) const XBOX_BUTTON_VIEW: &str = include_str!("Vector/xbox_button_view.svg");
pub(crate) const XBOX_DPAD_DOWN: &str = include_str!("Vector/xbox_dpad_down.svg");
pub(crate) const XBOX_DPAD_LEFT: &str = include_str!("Vector/xbox_dpad_left.svg");
pub(crate) const XBOX_DPAD_RIGHT: &str = include_str!("Vector/xbox_dpad_right.svg");
pub(crate) const XBOX_DPAD_UP: &str = include_str!("Vector/xbox_dpad_up.svg");
pub(crate) const XBOX_ELITE_PADDLE_TOP_LEFT: &str =
    include_str!("Vector/xbox_elite_paddle_top_left.svg");
pub(crate) const XBOX_ELITE_PADDLE_TOP_RIGHT: &str =
    include_str!("Vector/xbox_elite_paddle_top_right.svg");
pub(crate) const XBOX_ELITE_PADDLE_BOTTOM_LEFT: &str =
    include_str!("Vector/xbox_elite_paddle_bottom_left.svg");
pub(crate) const XBOX_ELITE_PADDLE_BOTTOM_RIGHT: &str =
    include_str!("Vector/xbox_elite_paddle_bottom_right.svg");
pub(crate) const XBOX_GUIDE: &str = include_str!("Vector/xbox_guide.svg");
pub(crate) const XBOX_LB: &str = include_str!("Vector/xbox_lb.svg");
pub(crate) const XBOX_LT: &str = include_str!("Vector/xbox_lt.svg");
pub(crate) const XBOX_RB: &str = include_str!("Vector/xbox_rb.svg");
pub(crate) const XBOX_RT: &str = include_str!("Vector/xbox_rt.svg");
pub(crate) const XBOX_STICK_SIDE_L: &str = include_str!("Vector/xbox_stick_side_l.svg");
pub(crate) const XBOX_STICK_SIDE_R: &str = include_str!("Vector/xbox_stick_side_r.svg");
pub(crate) const XBOX_STICK_TOP_L: &str = include_str!("Vector/xbox_stick_top_l.svg");
pub(crate) const XBOX_STICK_TOP_R: &str = include_str!("Vector/xbox_stick_top_r.svg");
