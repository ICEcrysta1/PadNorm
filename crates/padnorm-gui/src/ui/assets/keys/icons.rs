//! 内置按键名称、图标选择与主题换色。

use iced_controls::graphics::recolored_svg;
use iced_controls::render::svg_renderer as svg;
use iced_controls::style::Color;
use padnorm_core::mapping::GamepadButton;
use padnorm_core::mapping::gamepad::models::OutputKind;
use padnorm_i18n::message;

use super::playstation;
use super::xbox;

fn uses_lettered_buttons(model: OutputKind) -> bool {
    match model {
        OutputKind::Xbox360 | OutputKind::Switch2Pro => true,
        OutputKind::DualSense | OutputKind::DualSenseEdge | OutputKind::DualShock4 => false,
    }
}

/// 左右摇杆的俯视图与按键沿用同一套素材。
pub(crate) fn stick_icons(model: OutputKind) -> (&'static str, &'static str) {
    if uses_lettered_buttons(model) {
        (xbox::XBOX_STICK_TOP_L, xbox::XBOX_STICK_TOP_R)
    } else {
        (playstation::PLAYSTATION_STICK_TOP_L, playstation::PLAYSTATION_STICK_TOP_R)
    }
}

/// 按钮身份按物理位置保存，任天堂的 ABXY 字母和 Xbox 相反。
fn button_art(button: GamepadButton, model: OutputKind) -> (bool, GamepadButton) {
    use GamepadButton::*;
    let button = match (model, button) {
        (OutputKind::Switch2Pro, South) => East,
        (OutputKind::Switch2Pro, East) => South,
        (OutputKind::Switch2Pro, West) => North,
        (OutputKind::Switch2Pro, North) => West,
        _ => button,
    };
    (uses_lettered_buttons(model), button)
}

/// 按设备型号选择显示名称，保留不受当前输出型号支持的按键名称。
pub(crate) fn button_label(button: GamepadButton, model: OutputKind) -> &'static str {
    if model == OutputKind::Switch2Pro {
        match button {
            GamepadButton::LeftShoulder => return "L",
            GamepadButton::RightShoulder => return "R",
            GamepadButton::LeftTrigger => return "ZL",
            GamepadButton::RightTrigger => return "ZR",
            GamepadButton::LeftPaddle => return "GL",
            GamepadButton::RightPaddle => return "GR",
            GamepadButton::Select => return "−",
            GamepadButton::Start => return "+",
            GamepadButton::Home => return "HOME",
            _ => {}
        }
    }
    if model == OutputKind::DualShock4 && button == GamepadButton::Select {
        return "SHARE";
    }
    match button_art(button, model) {
        (_, GamepadButton::DpadUp) => message::mapping_dpad_up(),
        (_, GamepadButton::DpadRight) => message::mapping_dpad_right(),
        (_, GamepadButton::DpadDown) => message::mapping_dpad_down(),
        (_, GamepadButton::DpadLeft) => message::mapping_dpad_left(),
        (true, GamepadButton::South) => message::xbox_a(),
        (true, GamepadButton::East) => message::xbox_b(),
        (true, GamepadButton::West) => message::xbox_x(),
        (true, GamepadButton::North) => message::xbox_y(),
        (true, GamepadButton::LeftShoulder) => message::xbox_lb(),
        (true, GamepadButton::RightShoulder) => message::xbox_rb(),
        (true, GamepadButton::LeftTrigger) => message::xbox_lt(),
        (true, GamepadButton::RightTrigger) => message::xbox_rt(),
        (true, GamepadButton::LeftStick) => message::xbox_ls(),
        (true, GamepadButton::RightStick) => message::xbox_rs(),
        (true, GamepadButton::Select) => message::xbox_back(),
        (true, GamepadButton::Start) => message::xbox_start(),
        (true, GamepadButton::Home) => message::xbox_guide(),
        (false, GamepadButton::South) => message::dualsense_cross(),
        (false, GamepadButton::East) => message::dualsense_circle(),
        (false, GamepadButton::West) => message::dualsense_square(),
        (false, GamepadButton::North) => message::dualsense_triangle(),
        (false, GamepadButton::LeftShoulder) => message::dualsense_l1(),
        (false, GamepadButton::RightShoulder) => message::dualsense_r1(),
        (false, GamepadButton::LeftTrigger) => message::dualsense_l2(),
        (false, GamepadButton::RightTrigger) => message::dualsense_r2(),
        (false, GamepadButton::LeftStick) => message::dualsense_l3(),
        (false, GamepadButton::RightStick) => message::dualsense_r3(),
        (false, GamepadButton::Select) => message::dualsense_create(),
        (false, GamepadButton::Start) => message::dualsense_options(),
        (false, GamepadButton::Home) => message::dualsense_ps(),
        (_, GamepadButton::Microphone) => message::dualsense_mute(),
        (_, GamepadButton::TouchpadClick) => message::dualsense_touchpad_press(),
        (_, GamepadButton::LeftFunction) => message::dualsense_fn_left(),
        (_, GamepadButton::RightFunction) => message::dualsense_fn_right(),
        (_, GamepadButton::LeftPaddle) => message::dualsense_rear_left(),
        (_, GamepadButton::RightPaddle) => message::dualsense_rear_right(),
    }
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
    use GamepadButton::*;
    let source = match button_art(button, output) {
        (true, South) => xbox::XBOX_BUTTON_A,
        (true, East) => xbox::XBOX_BUTTON_B,
        (true, West) => xbox::XBOX_BUTTON_X,
        (true, North) => xbox::XBOX_BUTTON_Y,
        (true, DpadUp) => xbox::XBOX_DPAD_UP,
        (true, DpadRight) => xbox::XBOX_DPAD_RIGHT,
        (true, DpadDown) => xbox::XBOX_DPAD_DOWN,
        (true, DpadLeft) => xbox::XBOX_DPAD_LEFT,
        (true, LeftShoulder) => xbox::XBOX_LB,
        (true, RightShoulder) => xbox::XBOX_RB,
        (true, LeftTrigger) => xbox::XBOX_LT,
        (true, RightTrigger) => xbox::XBOX_RT,
        (true, LeftStick) => xbox::XBOX_STICK_SIDE_L,
        (true, RightStick) => xbox::XBOX_STICK_SIDE_R,
        (true, Select) => xbox::XBOX_BUTTON_VIEW,
        (true, Start) => xbox::XBOX_BUTTON_MENU,
        (true, Home) => xbox::XBOX_GUIDE,
        (false, South) => playstation::PLAYSTATION_BUTTON_CROSS,
        (false, East) => playstation::PLAYSTATION_BUTTON_CIRCLE,
        (false, West) => playstation::PLAYSTATION_BUTTON_SQUARE,
        (false, North) => playstation::PLAYSTATION_BUTTON_TRIANGLE,
        (false, DpadUp) => playstation::PLAYSTATION_DPAD_UP,
        (false, DpadRight) => playstation::PLAYSTATION_DPAD_RIGHT,
        (false, DpadDown) => playstation::PLAYSTATION_DPAD_DOWN,
        (false, DpadLeft) => playstation::PLAYSTATION_DPAD_LEFT,
        (false, LeftShoulder) => playstation::PLAYSTATION_TRIGGER_L1_ALTERNATIVE,
        (false, RightShoulder) => playstation::PLAYSTATION_TRIGGER_R1_ALTERNATIVE,
        (false, LeftTrigger) => playstation::PLAYSTATION_TRIGGER_L2_ALTERNATIVE,
        (false, RightTrigger) => playstation::PLAYSTATION_TRIGGER_R2_ALTERNATIVE,
        (false, LeftStick) => playstation::PLAYSTATION_STICK_SIDE_L,
        (false, RightStick) => playstation::PLAYSTATION_STICK_SIDE_R,
        (false, Select) => playstation::PLAYSTATION5_BUTTON_CREATE,
        (false, Start) => playstation::PLAYSTATION5_BUTTON_OPTIONS,
        (false, Home) => playstation::PLAYSTATION_BUTTON_ANALOG,
        (_, Microphone) => playstation::PLAYSTATION5_BUTTON_MUTE,
        (_, TouchpadClick) => playstation::PLAYSTATION5_TOUCHPAD_PRESS,
        (_, LeftFunction) => playstation::PLAYSTATION5_ELITE_FN_L,
        (_, RightFunction) => playstation::PLAYSTATION5_ELITE_FN_R,
        (_, LeftPaddle) => playstation::PLAYSTATION5_ELITE_LB,
        (_, RightPaddle) => playstation::PLAYSTATION5_ELITE_RB,
    };
    recolor_icon(source, foreground)
}
