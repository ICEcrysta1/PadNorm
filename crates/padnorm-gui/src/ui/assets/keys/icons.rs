//! 内置按键名称、图标选择与主题换色。

use iced_controls::graphics::recolored_svg;
use iced_controls::render::svg_renderer as svg;
use iced_controls::style::Color;
use padnorm_core::mapping::GamepadButton;
use padnorm_core::mapping::gamepad::models::OutputKind;
use padnorm_i18n::message;

use super::playstation;
use super::switch;
use super::xbox;
use crate::assets::navigation;

enum IconSet {
    Xbox,
    PlayStation,
    Switch,
}

fn icon_set(model: OutputKind) -> IconSet {
    match model {
        OutputKind::DualSense | OutputKind::DualSenseEdge | OutputKind::DualShock4 => {
            IconSet::PlayStation
        }
        OutputKind::Switch2Pro => IconSet::Switch,
        // 与未识别手柄的默认输出保持一致。
        _ => IconSet::Xbox,
    }
}

/// 左右摇杆的俯视图与按键沿用同一套素材。
pub(crate) fn stick_icons(model: OutputKind) -> (&'static str, &'static str) {
    match icon_set(model) {
        IconSet::Xbox => (xbox::XBOX_STICK_TOP_L, xbox::XBOX_STICK_TOP_R),
        IconSet::Switch => (switch::SWITCH_STICK_TOP_L, switch::SWITCH_STICK_TOP_R),
        IconSet::PlayStation => (
            playstation::PLAYSTATION_STICK_TOP_L,
            playstation::PLAYSTATION_STICK_TOP_R,
        ),
    }
}

/// 按物理位置同时选择名称和图标。
fn button_art(button: GamepadButton, model: OutputKind) -> (&'static str, &'static str) {
    use GamepadButton::*;
    use IconSet::*;

    match (icon_set(model), button) {
        (Xbox, South) => (message::mapping_button_a(), xbox::XBOX_BUTTON_A),
        (Xbox, East) => (message::mapping_button_b(), xbox::XBOX_BUTTON_B),
        (Xbox, West) => (message::mapping_button_x(), xbox::XBOX_BUTTON_X),
        (Xbox, North) => (message::mapping_button_y(), xbox::XBOX_BUTTON_Y),
        (Xbox, DpadUp) => (message::mapping_dpad_up(), xbox::XBOX_DPAD_UP),
        (Xbox, DpadRight) => (message::mapping_dpad_right(), xbox::XBOX_DPAD_RIGHT),
        (Xbox, DpadDown) => (message::mapping_dpad_down(), xbox::XBOX_DPAD_DOWN),
        (Xbox, DpadLeft) => (message::mapping_dpad_left(), xbox::XBOX_DPAD_LEFT),
        (Xbox, LeftShoulder) => (message::xbox_lb(), xbox::XBOX_LB),
        (Xbox, RightShoulder) => (message::xbox_rb(), xbox::XBOX_RB),
        (Xbox, LeftTrigger) => (message::xbox_lt(), xbox::XBOX_LT),
        (Xbox, RightTrigger) => (message::xbox_rt(), xbox::XBOX_RT),
        (Xbox, LeftStick) => (message::mapping_left_stick_press(), xbox::XBOX_STICK_SIDE_L),
        (Xbox, RightStick) => (
            message::mapping_right_stick_press(),
            xbox::XBOX_STICK_SIDE_R,
        ),
        (Xbox, Back) => (message::xbox_back(), xbox::XBOX_BUTTON_VIEW),
        (Xbox, Start) => (message::xbox_start(), xbox::XBOX_BUTTON_MENU),
        (Xbox, Guide) => (message::xbox_guide(), xbox::XBOX_GUIDE),

        (Switch, South) => (message::mapping_button_b(), switch::SWITCH_BUTTON_B),
        (Switch, East) => (message::mapping_button_a(), switch::SWITCH_BUTTON_A),
        (Switch, West) => (message::mapping_button_y(), switch::SWITCH_BUTTON_Y),
        (Switch, North) => (message::mapping_button_x(), switch::SWITCH_BUTTON_X),
        (Switch, DpadUp) => (message::mapping_dpad_up(), switch::SWITCH_DPAD_UP),
        (Switch, DpadRight) => (message::mapping_dpad_right(), switch::SWITCH_DPAD_RIGHT),
        (Switch, DpadDown) => (message::mapping_dpad_down(), switch::SWITCH_DPAD_DOWN),
        (Switch, DpadLeft) => (message::mapping_dpad_left(), switch::SWITCH_DPAD_LEFT),
        (Switch, LeftShoulder) => ("L", switch::SWITCH_BUTTON_L),
        (Switch, RightShoulder) => ("R", switch::SWITCH_BUTTON_R),
        (Switch, LeftTrigger) => ("ZL", switch::SWITCH_BUTTON_ZL),
        (Switch, RightTrigger) => ("ZR", switch::SWITCH_BUTTON_ZR),
        (Switch, LeftStick) => (
            message::mapping_left_stick_press(),
            switch::SWITCH_STICK_SIDE_L,
        ),
        (Switch, RightStick) => (
            message::mapping_right_stick_press(),
            switch::SWITCH_STICK_SIDE_R,
        ),
        (Switch, Back) => ("−", switch::SWITCH_BUTTON_MINUS),
        (Switch, Start) => ("+", switch::SWITCH_BUTTON_PLUS),
        (Switch, Guide) => ("HOME", switch::SWITCH_BUTTON_HOME),
        (Switch, Misc1) => (message::mapping_capture(), switch::SWITCH_BUTTON_CAPTURE),
        (Switch, Misc2) => (message::mapping_button_c(), switch::SWITCH_BUTTON_C),
        (Switch, LeftPaddle1) => ("GL", switch::SWITCH_BUTTON_GL),
        (Switch, RightPaddle1) => ("GR", switch::SWITCH_BUTTON_GR),

        (PlayStation, South) => (
            message::dualsense_cross(),
            playstation::PLAYSTATION_BUTTON_CROSS,
        ),
        (PlayStation, East) => (
            message::dualsense_circle(),
            playstation::PLAYSTATION_BUTTON_CIRCLE,
        ),
        (PlayStation, West) => (
            message::dualsense_square(),
            playstation::PLAYSTATION_BUTTON_SQUARE,
        ),
        (PlayStation, North) => (
            message::dualsense_triangle(),
            playstation::PLAYSTATION_BUTTON_TRIANGLE,
        ),
        (PlayStation, DpadUp) => (message::mapping_dpad_up(), playstation::PLAYSTATION_DPAD_UP),
        (PlayStation, DpadRight) => (
            message::mapping_dpad_right(),
            playstation::PLAYSTATION_DPAD_RIGHT,
        ),
        (PlayStation, DpadDown) => (
            message::mapping_dpad_down(),
            playstation::PLAYSTATION_DPAD_DOWN,
        ),
        (PlayStation, DpadLeft) => (
            message::mapping_dpad_left(),
            playstation::PLAYSTATION_DPAD_LEFT,
        ),
        (PlayStation, LeftShoulder) => (
            message::dualsense_l1(),
            playstation::PLAYSTATION_TRIGGER_L1_ALTERNATIVE,
        ),
        (PlayStation, RightShoulder) => (
            message::dualsense_r1(),
            playstation::PLAYSTATION_TRIGGER_R1_ALTERNATIVE,
        ),
        (PlayStation, LeftTrigger) => (
            message::dualsense_l2(),
            playstation::PLAYSTATION_TRIGGER_L2_ALTERNATIVE,
        ),
        (PlayStation, RightTrigger) => (
            message::dualsense_r2(),
            playstation::PLAYSTATION_TRIGGER_R2_ALTERNATIVE,
        ),
        (PlayStation, LeftStick) => (
            message::dualsense_l3(),
            playstation::PLAYSTATION_STICK_SIDE_L,
        ),
        (PlayStation, RightStick) => (
            message::dualsense_r3(),
            playstation::PLAYSTATION_STICK_SIDE_R,
        ),
        (PlayStation, Back) if model == OutputKind::DualShock4 => {
            ("SHARE", playstation::PLAYSTATION5_BUTTON_CREATE)
        }
        (PlayStation, Back) => (
            message::dualsense_create(),
            playstation::PLAYSTATION5_BUTTON_CREATE,
        ),
        (PlayStation, Start) => (
            message::dualsense_options(),
            playstation::PLAYSTATION5_BUTTON_OPTIONS,
        ),
        (PlayStation, Guide) => (
            message::dualsense_ps(),
            playstation::PLAYSTATION_BUTTON_ANALOG,
        ),

        // 切换输出后保留已知扩展键的原意，缺少对应键的设备也能回显旧绑定。
        (PlayStation, Misc1) if model.supports_button(Misc1) => (
            message::dualsense_mute(),
            playstation::PLAYSTATION5_BUTTON_MUTE,
        ),
        (PlayStation | Xbox, Misc1 | Misc2) | (_, Misc3 | Misc4 | Misc5 | Misc6) => {
            (button.name(), navigation::GAMEPAD)
        }
        (_, Touchpad) => (
            message::dualsense_touchpad_press(),
            playstation::PLAYSTATION5_TOUCHPAD_PRESS,
        ),
        (PlayStation | Xbox, LeftPaddle1) => (
            message::dualsense_rear_left(),
            playstation::PLAYSTATION5_ELITE_LB,
        ),
        (PlayStation | Xbox, RightPaddle1) => (
            message::dualsense_rear_right(),
            playstation::PLAYSTATION5_ELITE_RB,
        ),
        (_, LeftPaddle2) => (
            message::dualsense_fn_left(),
            playstation::PLAYSTATION5_ELITE_FN_L,
        ),
        (_, RightPaddle2) => (
            message::dualsense_fn_right(),
            playstation::PLAYSTATION5_ELITE_FN_R,
        ),
    }
}

pub(crate) fn button_label(button: GamepadButton, model: OutputKind) -> &'static str {
    button_art(button, model).0
}

/// 将内置图标的白色和近白色前景替换为主题颜色，保留彩色符号。
pub(crate) fn recolor_icon(source: &'static str, foreground: Color) -> svg::Handle {
    recolored_svg(source, &["#FFFFFF", "#ffffff", "#EEF2F6"], foreground)
}

pub(crate) fn button_icon(
    button: GamepadButton,
    output: OutputKind,
    foreground: Color,
) -> svg::Handle {
    recolor_icon(button_art(button, output).1, foreground)
}
