//! 根据手柄型号和触摸板分区选择控件名称。

use padnorm_core::mapping::GamepadButton;
use padnorm_core::mapping::TouchpadAction;
use padnorm_core::mapping::TouchpadId;
use padnorm_core::mapping::TouchpadRegion;
use padnorm_core::mapping::TouchpadSide;
use padnorm_core::mapping::gamepad::models::DeviceDefinition;
use padnorm_core::mapping::gamepad::models::InputCapabilities;
use padnorm_core::mapping::gamepad::models::OutputKind;
use padnorm_core::mapping::gamepad::models::STEAM_CONTROLLER;
use padnorm_i18n::message;

enum Family {
    Xbox,
    PlayStation,
    NintendoSwitch,
}

fn family(model: OutputKind) -> Family {
    match model {
        OutputKind::DualSense | OutputKind::DualSenseEdge | OutputKind::DualShock4 => {
            Family::PlayStation
        }
        OutputKind::NintendoSwitch2Pro => Family::NintendoSwitch,
        // 与未识别手柄的默认输出保持一致。
        _ => Family::Xbox,
    }
}

pub(crate) fn button_label(button: GamepadButton, device: &DeviceDefinition) -> &'static str {
    use Family::*;
    use GamepadButton::*;

    if device == &STEAM_CONTROLLER {
        match button {
            Guide => return "Steam",
            Misc1 => return message::gamepad_quick_access(),
            Misc3 => return message::gamepad_left_stick_touch(),
            Misc4 => return message::gamepad_right_stick_touch(),
            Misc5 => return message::gamepad_left_grip_touch(),
            Misc6 => return message::gamepad_right_grip_touch(),
            LeftPaddle1 => return "L4",
            RightPaddle1 => return "R4",
            LeftPaddle2 => return "L5",
            RightPaddle2 => return "R5",
            _ => {}
        }
    }
    let model = device.default_output;
    match (button, family(model)) {
        (South, Xbox) | (East, NintendoSwitch) => message::gamepad_button_a(),
        (East, Xbox) | (South, NintendoSwitch) => message::gamepad_button_b(),
        (West, Xbox) | (North, NintendoSwitch) => message::gamepad_button_x(),
        (North, Xbox) | (West, NintendoSwitch) => message::gamepad_button_y(),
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
        (Back, NintendoSwitch) => message::gamepad_button_minus(),
        (Start, Xbox) => message::gamepad_start(),
        (Start, PlayStation) => message::gamepad_options(),
        (Start, NintendoSwitch) => message::gamepad_button_plus(),
        (Guide, Xbox) => message::gamepad_button_xbox(),
        (Guide, PlayStation) => message::gamepad_button_ps(),
        (Guide, NintendoSwitch) => message::gamepad_button_home(),
        (Misc1, PlayStation) if model.supports_button(Misc1) => message::gamepad_mute(),
        (Misc1, NintendoSwitch) => message::gamepad_capture(),
        (Misc2, NintendoSwitch) => message::gamepad_button_c(),
        (Misc1 | Misc2 | Misc3 | Misc4 | Misc5 | Misc6, _) => button.name(),
        (Touchpad, _) => message::gamepad_touchpad_press(),
        (LeftPaddle1, NintendoSwitch) => message::gamepad_button_gl(),
        (RightPaddle1, NintendoSwitch) => message::gamepad_button_gr(),
        (LeftPaddle1, _) => message::gamepad_left_paddle1(),
        (RightPaddle1, _) => message::gamepad_right_paddle1(),
        (LeftPaddle2, _) if model == OutputKind::DualSenseEdge => message::gamepad_left_fn(),
        (RightPaddle2, _) if model == OutputKind::DualSenseEdge => message::gamepad_right_fn(),
        (LeftPaddle2, _) => message::gamepad_left_paddle2(),
        (RightPaddle2, _) => message::gamepad_right_paddle2(),
    }
}

pub(crate) fn touchpad_label(
    region: TouchpadRegion,
    capabilities: InputCapabilities,
) -> &'static str {
    use TouchpadId::First;
    use TouchpadId::Second;
    use TouchpadSide::Left;
    use TouchpadSide::Right;
    use TouchpadSide::Whole;
    let dual = capabilities.touchpads().count() > 1;
    match (dual, region.pad, region.side) {
        (false, _, Whole) => message::gamepad_touchpad(),
        (false, _, Left) => message::gamepad_touchpad_left(),
        (false, _, Right) => message::gamepad_touchpad_right(),
        (true, First, Whole) => message::gamepad_left_touchpad(),
        (true, First, Left) => message::gamepad_left_touchpad_left(),
        (true, First, Right) => message::gamepad_left_touchpad_right(),
        (true, Second, Whole) => message::gamepad_right_touchpad(),
        (true, Second, Left) => message::gamepad_right_touchpad_left(),
        (true, Second, Right) => message::gamepad_right_touchpad_right(),
    }
}

pub(crate) fn touchpad_action_label(action: TouchpadAction) -> &'static str {
    match action {
        TouchpadAction::Touch => message::mapping_touch(),
        TouchpadAction::Press => message::mapping_press(),
    }
}
