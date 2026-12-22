#![expect(
    clippy::definition_in_module_root,
    reason = "在素材目录内按抽象控件声明各模式的图标"
)]

use super::Family;
use super::GamepadVisuals;
use crate::assets::gamepad;
use crate::assets::navigation;

pub(super) const DUALSENSE: GamepadVisuals = GamepadVisuals {
    art: gamepad::DUALSENSE,
    family: Family::PlayStation,
    south: include_str!("Vector/playstation_button_cross.svg"),
    east: include_str!("Vector/playstation_button_circle.svg"),
    west: include_str!("Vector/playstation_button_square.svg"),
    north: include_str!("Vector/playstation_button_triangle.svg"),
    dpad_up: include_str!("Vector/playstation_dpad_up.svg"),
    dpad_right: include_str!("Vector/playstation_dpad_right.svg"),
    dpad_down: include_str!("Vector/playstation_dpad_down.svg"),
    dpad_left: include_str!("Vector/playstation_dpad_left.svg"),
    left_shoulder: include_str!("Vector/playstation_trigger_l1_alternative.svg"),
    right_shoulder: include_str!("Vector/playstation_trigger_r1_alternative.svg"),
    left_trigger: include_str!("Vector/playstation_trigger_l2_alternative.svg"),
    right_trigger: include_str!("Vector/playstation_trigger_r2_alternative.svg"),
    left_stick_press: include_str!("Vector/playstation_stick_side_l.svg"),
    right_stick_press: include_str!("Vector/playstation_stick_side_r.svg"),
    left_stick: include_str!("Vector/playstation_stick_top_l.svg"),
    right_stick: include_str!("Vector/playstation_stick_top_r.svg"),
    back: include_str!("Vector/playstation5_button_create.svg"),
    start: include_str!("Vector/playstation5_button_options.svg"),
    guide: include_str!("Vector/playstation_button_analog.svg"),
    misc1: include_str!("Vector/playstation5_button_mute.svg"),
    misc2: navigation::GAMEPAD,
    misc3: navigation::GAMEPAD,
    misc4: navigation::GAMEPAD,
    misc5: navigation::GAMEPAD,
    misc6: navigation::GAMEPAD,
    touchpads: &[[
        include_str!("Vector/playstation5_touchpad_press_left.svg"),
        include_str!("Vector/playstation5_touchpad_press_right.svg"),
        include_str!("Vector/playstation5_touchpad_press.svg"),
    ]],
    left_paddle1: include_str!("Vector/playstation5_elite_lb.svg"),
    right_paddle1: include_str!("Vector/playstation5_elite_rb.svg"),
    left_paddle2: navigation::GAMEPAD,
    right_paddle2: navigation::GAMEPAD,
};

pub(super) const DUALSENSE_EDGE: GamepadVisuals = GamepadVisuals {
    art: gamepad::DUALSENSE_EDGE,
    left_paddle2: include_str!("Vector/playstation5_elite_fn_l.svg"),
    right_paddle2: include_str!("Vector/playstation5_elite_fn_r.svg"),
    ..DUALSENSE
};

pub(super) const DUALSHOCK_4: GamepadVisuals = GamepadVisuals {
    art: gamepad::DUALSHOCK_4,
    back: include_str!("Vector/playstation4_button_share.svg"),
    start: include_str!("Vector/playstation4_button_options.svg"),
    misc1: navigation::GAMEPAD,
    touchpads: &[[
        include_str!("Vector/playstation4_touchpad_press_left.svg"),
        include_str!("Vector/playstation4_touchpad_press_right.svg"),
        include_str!("Vector/playstation4_touchpad_press.svg"),
    ]],
    ..DUALSENSE
};
