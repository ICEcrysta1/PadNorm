#![expect(
    clippy::definition_in_module_root,
    reason = "在素材目录内按抽象控件声明图标"
)]

use super::Family;
use super::GamepadVisuals;
use crate::assets::gamepad;
use crate::assets::navigation;

pub(super) const STEAM_CONTROLLER: GamepadVisuals = GamepadVisuals {
    art: gamepad::STEAM_CONTROLLER,
    family: Family::Steam,
    south: include_str!("Vector/steamdeck_button_a.svg"),
    east: include_str!("Vector/steamdeck_button_b.svg"),
    west: include_str!("Vector/steamdeck_button_x.svg"),
    north: include_str!("Vector/steamdeck_button_y.svg"),
    dpad_up: include_str!("Vector/steamdeck_dpad_up.svg"),
    dpad_right: include_str!("Vector/steamdeck_dpad_right.svg"),
    dpad_down: include_str!("Vector/steamdeck_dpad_down.svg"),
    dpad_left: include_str!("Vector/steamdeck_dpad_left.svg"),
    left_shoulder: include_str!("Vector/steamdeck_button_l1.svg"),
    right_shoulder: include_str!("Vector/steamdeck_button_r1.svg"),
    left_trigger: include_str!("Vector/steamdeck_button_l2.svg"),
    right_trigger: include_str!("Vector/steamdeck_button_r2.svg"),
    left_stick_press: include_str!("Vector/steamdeck_stick_side_l.svg"),
    right_stick_press: include_str!("Vector/steamdeck_stick_side_r.svg"),
    left_stick: include_str!("Vector/steamdeck_stick_top_l.svg"),
    right_stick: include_str!("Vector/steamdeck_stick_top_r.svg"),
    back: include_str!("Vector/steamdeck_button_view.svg"),
    start: include_str!("Vector/steamdeck_button_options.svg"),
    guide: include_str!("Vector/steamdeck_button_guide.svg"),
    misc1: include_str!("Vector/steamdeck_button_quickaccess.svg"),
    misc2: navigation::GAMEPAD,
    misc3: include_str!("Vector/steamdeck_stick_l_press.svg"),
    misc4: include_str!("Vector/steamdeck_stick_r_press.svg"),
    misc5: include_str!("Vector/controller_steamdeck.svg"),
    misc6: include_str!("Vector/controller_steamdeck.svg"),
    touchpads: &[
        [
            include_str!("Vector/steamdeck_trackpad_l_left.svg"),
            include_str!("Vector/steamdeck_trackpad_l_right.svg"),
            include_str!("Vector/steamdeck_trackpad_l.svg"),
        ],
        [
            include_str!("Vector/steamdeck_trackpad_r_left.svg"),
            include_str!("Vector/steamdeck_trackpad_r_right.svg"),
            include_str!("Vector/steamdeck_trackpad_r.svg"),
        ],
    ],
    left_paddle1: include_str!("Vector/steamdeck_button_l4.svg"),
    right_paddle1: include_str!("Vector/steamdeck_button_r4.svg"),
    left_paddle2: include_str!("Vector/steamdeck_button_l5.svg"),
    right_paddle2: include_str!("Vector/steamdeck_button_r5.svg"),
};
