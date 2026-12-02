//! 内置按键图标的素材选择与主题换色。

use iced_controls::graphics::recolored_svg;
use iced_controls::render::svg_renderer as svg;
use iced_controls::style::Color;

use super::playstation;
use super::xbox;
use crate::mapping::GamepadButton;
use crate::mapping::gamepad::device::models::DeviceKind;

/// 将内置图标的白色和近白色前景替换为主题颜色，保留彩色符号。
pub(crate) fn recolor_icon(source: &'static str, foreground: Color) -> svg::Handle {
    recolored_svg(source, &["#FFFFFF", "#ffffff", "#EEF2F6"], foreground)
}

pub(crate) fn button_icon(
    button: GamepadButton,
    output: DeviceKind,
    foreground: Color,
) -> svg::Handle {
    // 配置中暂时无法由 Xbox 360 输出的绑定仍显示其原有目标图标。
    let source = if output == DeviceKind::Xbox360 && output.output_buttons().contains(&button) {
        match button {
            GamepadButton::South => xbox::XBOX_BUTTON_COLOR_A,
            GamepadButton::East => xbox::XBOX_BUTTON_COLOR_B,
            GamepadButton::West => xbox::XBOX_BUTTON_COLOR_X,
            GamepadButton::North => xbox::XBOX_BUTTON_COLOR_Y,
            GamepadButton::DpadUp => xbox::XBOX_DPAD_UP,
            GamepadButton::DpadRight => xbox::XBOX_DPAD_RIGHT,
            GamepadButton::DpadDown => xbox::XBOX_DPAD_DOWN,
            GamepadButton::DpadLeft => xbox::XBOX_DPAD_LEFT,
            GamepadButton::LeftShoulder => xbox::XBOX_LB,
            GamepadButton::RightShoulder => xbox::XBOX_RB,
            GamepadButton::LeftTrigger => xbox::XBOX_LT,
            GamepadButton::RightTrigger => xbox::XBOX_RT,
            GamepadButton::LeftStick => xbox::XBOX_STICK_SIDE_L,
            GamepadButton::RightStick => xbox::XBOX_STICK_SIDE_R,
            GamepadButton::Select => xbox::XBOX_BUTTON_VIEW,
            GamepadButton::Start => xbox::XBOX_BUTTON_MENU,
            GamepadButton::Home => xbox::XBOX_GUIDE,
            _ => unreachable!("Xbox 只展示其声明的控件"),
        }
    } else {
        match button {
            GamepadButton::South => playstation::PLAYSTATION_BUTTON_COLOR_CROSS,
            GamepadButton::East => playstation::PLAYSTATION_BUTTON_COLOR_CIRCLE,
            GamepadButton::West => playstation::PLAYSTATION_BUTTON_COLOR_SQUARE,
            GamepadButton::North => playstation::PLAYSTATION_BUTTON_COLOR_TRIANGLE,
            GamepadButton::DpadUp => playstation::PLAYSTATION_DPAD_UP,
            GamepadButton::DpadRight => playstation::PLAYSTATION_DPAD_RIGHT,
            GamepadButton::DpadDown => playstation::PLAYSTATION_DPAD_DOWN,
            GamepadButton::DpadLeft => playstation::PLAYSTATION_DPAD_LEFT,
            GamepadButton::LeftShoulder => playstation::PLAYSTATION_TRIGGER_L1_ALTERNATIVE,
            GamepadButton::RightShoulder => playstation::PLAYSTATION_TRIGGER_R1_ALTERNATIVE,
            GamepadButton::LeftTrigger => playstation::PLAYSTATION_TRIGGER_L2_ALTERNATIVE,
            GamepadButton::RightTrigger => playstation::PLAYSTATION_TRIGGER_R2_ALTERNATIVE,
            GamepadButton::LeftStick => playstation::PLAYSTATION_STICK_SIDE_L,
            GamepadButton::RightStick => playstation::PLAYSTATION_STICK_SIDE_R,
            GamepadButton::Select => playstation::PLAYSTATION5_BUTTON_CREATE,
            GamepadButton::Start => playstation::PLAYSTATION5_BUTTON_OPTIONS,
            GamepadButton::Home => playstation::PLAYSTATION_BUTTON_ANALOG,
            GamepadButton::Microphone => playstation::PLAYSTATION5_BUTTON_MUTE,
            GamepadButton::TouchpadClick => playstation::PLAYSTATION5_TOUCHPAD_PRESS,
            GamepadButton::LeftFunction => playstation::PLAYSTATION5_ELITE_FN_L,
            GamepadButton::RightFunction => playstation::PLAYSTATION5_ELITE_FN_R,
            GamepadButton::LeftPaddle => playstation::PLAYSTATION5_ELITE_LB,
            GamepadButton::RightPaddle => playstation::PLAYSTATION5_ELITE_RB,
        }
    };
    recolor_icon(source, foreground)
}
