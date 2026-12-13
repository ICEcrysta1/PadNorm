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

enum Family {
    Xbox,
    PlayStation,
    Switch,
}

fn family(model: OutputKind) -> Family {
    match model {
        OutputKind::DualSense | OutputKind::DualSenseEdge | OutputKind::DualShock4 => {
            Family::PlayStation
        }
        OutputKind::Switch2Pro => Family::Switch,
        // 与未识别手柄的默认输出保持一致。
        _ => Family::Xbox,
    }
}

/// 左右摇杆的俯视图与按键沿用同一套素材。
pub(crate) fn stick_icons(model: OutputKind) -> (&'static str, &'static str) {
    match family(model) {
        Family::Xbox => (xbox::XBOX_STICK_TOP_L, xbox::XBOX_STICK_TOP_R),
        Family::Switch => (switch::SWITCH_STICK_TOP_L, switch::SWITCH_STICK_TOP_R),
        Family::PlayStation => (
            playstation::PLAYSTATION_STICK_TOP_L,
            playstation::PLAYSTATION_STICK_TOP_R,
        ),
    }
}

pub(crate) fn button_label(button: GamepadButton, model: OutputKind) -> &'static str {
    use Family::*;
    use GamepadButton::*;

    match (button, family(model)) {
        (South, Xbox) | (East, Switch) => message::gamepad_button_a(),
        (East, Xbox) | (South, Switch) => message::gamepad_button_b(),
        (West, Xbox) | (North, Switch) => message::gamepad_button_x(),
        (North, Xbox) | (West, Switch) => message::gamepad_button_y(),
        (South, PlayStation) => message::gamepad_button_cross(),
        (East, PlayStation) => message::gamepad_button_circle(),
        (West, PlayStation) => message::gamepad_button_square(),
        (North, PlayStation) => message::gamepad_button_triangle(),
        (DpadUp, _) => message::gamepad_dpad_up(),
        (DpadRight, _) => message::gamepad_dpad_right(),
        (DpadDown, _) => message::gamepad_dpad_down(),
        (DpadLeft, _) => message::gamepad_dpad_left(),
        (LeftShoulder, _) => message::gamepad_left_shoulder(),
        (RightShoulder, _) => message::gamepad_right_shoulder(),
        (LeftTrigger, _) => message::gamepad_left_trigger(),
        (RightTrigger, _) => message::gamepad_right_trigger(),
        (LeftStick, _) => message::gamepad_left_stick_press(),
        (RightStick, _) => message::gamepad_right_stick_press(),
        (Back, Xbox) => message::gamepad_back(),
        (Back, PlayStation) if model == OutputKind::DualShock4 => message::gamepad_button_share(),
        (Back, PlayStation) => message::gamepad_create(),
        (Back, Switch) => message::gamepad_button_minus(),
        (Start, Xbox) => message::gamepad_start(),
        (Start, PlayStation) => message::gamepad_options(),
        (Start, Switch) => message::gamepad_button_plus(),
        (Guide, Xbox) => message::gamepad_button_xbox(),
        (Guide, PlayStation) => message::gamepad_button_ps(),
        (Guide, Switch) => message::gamepad_button_home(),
        (Misc1, PlayStation) if model.supports_button(Misc1) => message::gamepad_mute(),
        (Misc1, Switch) => message::gamepad_capture(),
        (Misc2, Switch) => message::gamepad_button_c(),
        (Misc1 | Misc2 | Misc3 | Misc4 | Misc5 | Misc6, _) => button.name(),
        (Touchpad, _) => message::gamepad_touchpad_press(),
        (LeftPaddle1, Switch) => message::gamepad_button_gl(),
        (RightPaddle1, Switch) => message::gamepad_button_gr(),
        (LeftPaddle1, _) => message::gamepad_left_paddle1(),
        (RightPaddle1, _) => message::gamepad_right_paddle1(),
        (LeftPaddle2, _) if model == OutputKind::DualSenseEdge => message::gamepad_left_fn(),
        (RightPaddle2, _) if model == OutputKind::DualSenseEdge => message::gamepad_right_fn(),
        (LeftPaddle2, _) => message::gamepad_left_paddle2(),
        (RightPaddle2, _) => message::gamepad_right_paddle2(),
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
    use Family::*;
    use GamepadButton::*;

    let source = match (family(output), button) {
        (Xbox, South) => xbox::XBOX_BUTTON_A,
        (Xbox, East) => xbox::XBOX_BUTTON_B,
        (Xbox, West) => xbox::XBOX_BUTTON_X,
        (Xbox, North) => xbox::XBOX_BUTTON_Y,
        (Xbox, DpadUp) => xbox::XBOX_DPAD_UP,
        (Xbox, DpadRight) => xbox::XBOX_DPAD_RIGHT,
        (Xbox, DpadDown) => xbox::XBOX_DPAD_DOWN,
        (Xbox, DpadLeft) => xbox::XBOX_DPAD_LEFT,
        (Xbox, LeftShoulder) => xbox::XBOX_LB,
        (Xbox, RightShoulder) => xbox::XBOX_RB,
        (Xbox, LeftTrigger) => xbox::XBOX_LT,
        (Xbox, RightTrigger) => xbox::XBOX_RT,
        (Xbox, LeftStick) => xbox::XBOX_STICK_SIDE_L,
        (Xbox, RightStick) => xbox::XBOX_STICK_SIDE_R,
        (Xbox, Back) => xbox::XBOX_BUTTON_VIEW,
        (Xbox, Start) => xbox::XBOX_BUTTON_MENU,
        (Xbox, Guide) => xbox::XBOX_GUIDE,
        (Xbox, LeftPaddle1) => xbox::XBOX_ELITE_PADDLE_TOP_LEFT,
        (Xbox, RightPaddle1) => xbox::XBOX_ELITE_PADDLE_TOP_RIGHT,

        (Switch, South) => switch::SWITCH_BUTTON_B,
        (Switch, East) => switch::SWITCH_BUTTON_A,
        (Switch, West) => switch::SWITCH_BUTTON_Y,
        (Switch, North) => switch::SWITCH_BUTTON_X,
        (Switch, DpadUp) => switch::SWITCH_DPAD_UP,
        (Switch, DpadRight) => switch::SWITCH_DPAD_RIGHT,
        (Switch, DpadDown) => switch::SWITCH_DPAD_DOWN,
        (Switch, DpadLeft) => switch::SWITCH_DPAD_LEFT,
        (Switch, LeftShoulder) => switch::SWITCH_BUTTON_L,
        (Switch, RightShoulder) => switch::SWITCH_BUTTON_R,
        (Switch, LeftTrigger) => switch::SWITCH_BUTTON_ZL,
        (Switch, RightTrigger) => switch::SWITCH_BUTTON_ZR,
        (Switch, LeftStick) => switch::SWITCH_STICK_SIDE_L,
        (Switch, RightStick) => switch::SWITCH_STICK_SIDE_R,
        (Switch, Back) => switch::SWITCH_BUTTON_MINUS,
        (Switch, Start) => switch::SWITCH_BUTTON_PLUS,
        (Switch, Guide) => switch::SWITCH_BUTTON_HOME,
        (Switch, Misc1) => switch::SWITCH_BUTTON_CAPTURE,
        (Switch, Misc2) => switch::SWITCH_BUTTON_C,
        (Switch, LeftPaddle1) => switch::SWITCH_BUTTON_GL,
        (Switch, RightPaddle1) => switch::SWITCH_BUTTON_GR,

        (PlayStation, South) => playstation::PLAYSTATION_BUTTON_CROSS,
        (PlayStation, East) => playstation::PLAYSTATION_BUTTON_CIRCLE,
        (PlayStation, West) => playstation::PLAYSTATION_BUTTON_SQUARE,
        (PlayStation, North) => playstation::PLAYSTATION_BUTTON_TRIANGLE,
        (PlayStation, DpadUp) => playstation::PLAYSTATION_DPAD_UP,
        (PlayStation, DpadRight) => playstation::PLAYSTATION_DPAD_RIGHT,
        (PlayStation, DpadDown) => playstation::PLAYSTATION_DPAD_DOWN,
        (PlayStation, DpadLeft) => playstation::PLAYSTATION_DPAD_LEFT,
        (PlayStation, LeftShoulder) => playstation::PLAYSTATION_TRIGGER_L1_ALTERNATIVE,
        (PlayStation, RightShoulder) => playstation::PLAYSTATION_TRIGGER_R1_ALTERNATIVE,
        (PlayStation, LeftTrigger) => playstation::PLAYSTATION_TRIGGER_L2_ALTERNATIVE,
        (PlayStation, RightTrigger) => playstation::PLAYSTATION_TRIGGER_R2_ALTERNATIVE,
        (PlayStation, LeftStick) => playstation::PLAYSTATION_STICK_SIDE_L,
        (PlayStation, RightStick) => playstation::PLAYSTATION_STICK_SIDE_R,
        (PlayStation, Back) => playstation::PLAYSTATION5_BUTTON_CREATE,
        (PlayStation, Start) => playstation::PLAYSTATION5_BUTTON_OPTIONS,
        (PlayStation, Guide) => playstation::PLAYSTATION_BUTTON_ANALOG,
        (PlayStation, Misc1) if output.supports_button(Misc1) => {
            playstation::PLAYSTATION5_BUTTON_MUTE
        }
        (PlayStation, LeftPaddle1) => playstation::PLAYSTATION5_ELITE_LB,
        (PlayStation, RightPaddle1) => playstation::PLAYSTATION5_ELITE_RB,
        (PlayStation, LeftPaddle2) if output == OutputKind::DualSenseEdge => {
            playstation::PLAYSTATION5_ELITE_FN_L
        }
        (PlayStation, RightPaddle2) if output == OutputKind::DualSenseEdge => {
            playstation::PLAYSTATION5_ELITE_FN_R
        }

        (_, Misc1 | Misc2 | Misc3 | Misc4 | Misc5 | Misc6) => navigation::GAMEPAD,
        (_, Touchpad) => playstation::PLAYSTATION5_TOUCHPAD_PRESS,
        (_, LeftPaddle2) => xbox::XBOX_ELITE_PADDLE_BOTTOM_LEFT,
        (_, RightPaddle2) => xbox::XBOX_ELITE_PADDLE_BOTTOM_RIGHT,
    };
    recolor_icon(source, foreground)
}
