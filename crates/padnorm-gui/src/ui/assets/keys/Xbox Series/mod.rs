#![expect(
    clippy::definition_in_module_root,
    reason = "在素材目录内按抽象控件声明各模式的图标"
)]

use super::Family;
use super::GamepadVisuals;
use crate::assets::gamepad;
use crate::assets::navigation;

pub(super) const XBOX_360: GamepadVisuals = GamepadVisuals {
    art: gamepad::XBOX_SERIES_S,
    family: Family::Xbox,
    south: include_str!("Vector/xbox_button_a.svg"),
    east: include_str!("Vector/xbox_button_b.svg"),
    west: include_str!("Vector/xbox_button_x.svg"),
    north: include_str!("Vector/xbox_button_y.svg"),
    dpad_up: include_str!("Vector/xbox_dpad_up.svg"),
    dpad_right: include_str!("Vector/xbox_dpad_right.svg"),
    dpad_down: include_str!("Vector/xbox_dpad_down.svg"),
    dpad_left: include_str!("Vector/xbox_dpad_left.svg"),
    left_shoulder: include_str!("Vector/xbox_lb.svg"),
    right_shoulder: include_str!("Vector/xbox_rb.svg"),
    left_trigger: include_str!("Vector/xbox_lt.svg"),
    right_trigger: include_str!("Vector/xbox_rt.svg"),
    left_stick_press: include_str!("Vector/xbox_stick_side_l.svg"),
    right_stick_press: include_str!("Vector/xbox_stick_side_r.svg"),
    left_stick: include_str!("Vector/xbox_stick_top_l.svg"),
    right_stick: include_str!("Vector/xbox_stick_top_r.svg"),
    back: include_str!("Vector/xbox_button_view.svg"),
    start: include_str!("Vector/xbox_button_menu.svg"),
    guide: include_str!("Vector/xbox_guide.svg"),
    misc1: navigation::GAMEPAD,
    misc2: navigation::GAMEPAD,
    misc3: navigation::GAMEPAD,
    misc4: navigation::GAMEPAD,
    misc5: navigation::GAMEPAD,
    misc6: navigation::GAMEPAD,
    touchpads: &[],
    left_paddle1: include_str!("Vector/xbox_elite_paddle_top_left.svg"),
    right_paddle1: include_str!("Vector/xbox_elite_paddle_top_right.svg"),
    left_paddle2: include_str!("Vector/xbox_elite_paddle_bottom_left.svg"),
    right_paddle2: include_str!("Vector/xbox_elite_paddle_bottom_right.svg"),
};
