#![expect(
    clippy::definition_in_module_root,
    reason = "在素材目录内按抽象控件声明各模式的图标"
)]

use super::Family;
use super::GamepadVisuals;
use crate::assets::gamepad;
use crate::assets::navigation;

pub(super) const NINTENDO_SWITCH_PRO: GamepadVisuals = GamepadVisuals {
    art: gamepad::NINTENDO_SWITCH_PRO,
    ..NINTENDO_SWITCH_2_PRO
};

pub(super) const NINTENDO_SWITCH_2_PRO: GamepadVisuals = GamepadVisuals {
    art: gamepad::NINTENDO_SWITCH_2_PRO,
    family: Family::NintendoSwitch,
    south: include_str!("Vector/switch_button_b.svg"),
    east: include_str!("Vector/switch_button_a.svg"),
    west: include_str!("Vector/switch_button_y.svg"),
    north: include_str!("Vector/switch_button_x.svg"),
    dpad_up: include_str!("Vector/switch_dpad_up.svg"),
    dpad_right: include_str!("Vector/switch_dpad_right.svg"),
    dpad_down: include_str!("Vector/switch_dpad_down.svg"),
    dpad_left: include_str!("Vector/switch_dpad_left.svg"),
    left_shoulder: include_str!("Vector/switch_button_l.svg"),
    right_shoulder: include_str!("Vector/switch_button_r.svg"),
    left_trigger: include_str!("Vector/switch_button_zl.svg"),
    right_trigger: include_str!("Vector/switch_button_zr.svg"),
    left_stick_press: include_str!("Vector/switch_stick_side_l.svg"),
    right_stick_press: include_str!("Vector/switch_stick_side_r.svg"),
    left_stick: include_str!("Vector/switch_stick_top_l.svg"),
    right_stick: include_str!("Vector/switch_stick_top_r.svg"),
    back: include_str!("Vector/switch_button_minus.svg"),
    start: include_str!("Vector/switch_button_plus.svg"),
    guide: include_str!("Vector/switch_button_home.svg"),
    // 素材包用 sync 命名了截图键的方框圆环图标。
    misc1: include_str!("Vector/switch_button_sync.svg"),
    misc2: include_str!("Vector/switch_button_c.svg"),
    misc3: navigation::GAMEPAD,
    misc4: navigation::GAMEPAD,
    misc5: navigation::GAMEPAD,
    misc6: navigation::GAMEPAD,
    touchpads: &[],
    left_paddle1: include_str!("Vector/switch_button_gl.svg"),
    right_paddle1: include_str!("Vector/switch_button_gr.svg"),
    left_paddle2: navigation::GAMEPAD,
    right_paddle2: navigation::GAMEPAD,
};
