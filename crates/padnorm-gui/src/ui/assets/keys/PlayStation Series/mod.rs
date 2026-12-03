#![expect(
    clippy::definition_in_module_root,
    reason = "资源分类入口集中声明嵌入资源"
)]

pub(crate) const PLAYSTATION5_BUTTON_CREATE: &str =
    include_str!("Vector/playstation5_button_create.svg");
pub(crate) const PLAYSTATION5_BUTTON_MUTE: &str =
    include_str!("Vector/playstation5_button_mute.svg");
pub(crate) const PLAYSTATION5_BUTTON_OPTIONS: &str =
    include_str!("Vector/playstation5_button_options.svg");
pub(crate) const PLAYSTATION5_ELITE_FN_L: &str = include_str!("Vector/playstation5_elite_fn_l.svg");
pub(crate) const PLAYSTATION5_ELITE_FN_R: &str = include_str!("Vector/playstation5_elite_fn_r.svg");
pub(crate) const PLAYSTATION5_ELITE_LB: &str = include_str!("Vector/playstation5_elite_lb.svg");
pub(crate) const PLAYSTATION5_ELITE_RB: &str = include_str!("Vector/playstation5_elite_rb.svg");
pub(crate) const PLAYSTATION5_TOUCHPAD_PRESS: &str =
    include_str!("Vector/playstation5_touchpad_press.svg");
pub(crate) const PLAYSTATION5_TOUCHPAD_PRESS_LEFT: &str =
    include_str!("Vector/playstation5_touchpad_press_left.svg");
pub(crate) const PLAYSTATION5_TOUCHPAD_PRESS_RIGHT: &str =
    include_str!("Vector/playstation5_touchpad_press_right.svg");
pub(crate) const PLAYSTATION_BUTTON_ANALOG: &str =
    include_str!("Vector/playstation_button_analog.svg");
pub(crate) const PLAYSTATION_BUTTON_COLOR_CIRCLE: &str =
    include_str!("Vector/playstation_button_color_circle.svg");
pub(crate) const PLAYSTATION_BUTTON_COLOR_CROSS: &str =
    include_str!("Vector/playstation_button_color_cross.svg");
pub(crate) const PLAYSTATION_BUTTON_COLOR_SQUARE: &str =
    include_str!("Vector/playstation_button_color_square.svg");
pub(crate) const PLAYSTATION_BUTTON_COLOR_TRIANGLE: &str =
    include_str!("Vector/playstation_button_color_triangle.svg");
pub(crate) const PLAYSTATION_DPAD_DOWN: &str = include_str!("Vector/playstation_dpad_down.svg");
pub(crate) const PLAYSTATION_DPAD_LEFT: &str = include_str!("Vector/playstation_dpad_left.svg");
pub(crate) const PLAYSTATION_DPAD_RIGHT: &str = include_str!("Vector/playstation_dpad_right.svg");
pub(crate) const PLAYSTATION_DPAD_UP: &str = include_str!("Vector/playstation_dpad_up.svg");
pub(crate) const PLAYSTATION_STICK_SIDE_L: &str =
    include_str!("Vector/playstation_stick_side_l.svg");
pub(crate) const PLAYSTATION_STICK_SIDE_R: &str =
    include_str!("Vector/playstation_stick_side_r.svg");
pub(crate) const PLAYSTATION_STICK_TOP_L: &str = include_str!("Vector/playstation_stick_top_l.svg");
pub(crate) const PLAYSTATION_STICK_TOP_R: &str = include_str!("Vector/playstation_stick_top_r.svg");
pub(crate) const PLAYSTATION_TRIGGER_L1_ALTERNATIVE: &str =
    include_str!("Vector/playstation_trigger_l1_alternative.svg");
pub(crate) const PLAYSTATION_TRIGGER_L2_ALTERNATIVE: &str =
    include_str!("Vector/playstation_trigger_l2_alternative.svg");
pub(crate) const PLAYSTATION_TRIGGER_R1_ALTERNATIVE: &str =
    include_str!("Vector/playstation_trigger_r1_alternative.svg");
pub(crate) const PLAYSTATION_TRIGGER_R2_ALTERNATIVE: &str =
    include_str!("Vector/playstation_trigger_r2_alternative.svg");
