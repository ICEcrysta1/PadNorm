//! 由输入型号或映射输出选择一套按键、摇杆和触摸板素材。

use iced_controls::graphics::recolored_svg;
use iced_controls::render::svg_renderer as svg;
use iced_controls::style::Color;
use padnorm_core::mapping::GamepadButton;
use padnorm_core::mapping::TouchpadId;
use padnorm_core::mapping::TouchpadRegion;
use padnorm_core::mapping::TouchpadSide;
use padnorm_core::mapping::gamepad::models::DeviceDefinition;
use padnorm_core::mapping::gamepad::models::OutputKind;
use padnorm_core::mapping::gamepad::models::STEAM_CONTROLLER;

use super::nintendo_switch;
use super::playstation;
use super::steam;
use super::xbox;
use crate::assets::navigation;

/// 所有模式按同一组抽象控件取图，按压使用摇杆侧视图，轴使用俯视图。
pub(crate) struct GamepadVisuals {
    pub(super) south: &'static str,
    pub(super) east: &'static str,
    pub(super) west: &'static str,
    pub(super) north: &'static str,
    pub(super) dpad_up: &'static str,
    pub(super) dpad_right: &'static str,
    pub(super) dpad_down: &'static str,
    pub(super) dpad_left: &'static str,
    pub(super) left_shoulder: &'static str,
    pub(super) right_shoulder: &'static str,
    pub(super) left_trigger: &'static str,
    pub(super) right_trigger: &'static str,
    pub(super) left_stick_press: &'static str,
    pub(super) right_stick_press: &'static str,
    pub(crate) left_stick: &'static str,
    pub(crate) right_stick: &'static str,
    pub(super) back: &'static str,
    pub(super) start: &'static str,
    pub(super) guide: &'static str,
    pub(super) misc1: &'static str,
    pub(super) misc2: &'static str,
    pub(super) misc3: &'static str,
    pub(super) misc4: &'static str,
    pub(super) misc5: &'static str,
    pub(super) misc6: &'static str,
    /// 各实体板的图标按 TouchpadSide 的索引排列。
    pub(super) touchpads: &'static [[&'static str; 3]],
    pub(super) left_paddle1: &'static str,
    pub(super) right_paddle1: &'static str,
    pub(super) left_paddle2: &'static str,
    pub(super) right_paddle2: &'static str,
}

pub(crate) fn visuals(device: &DeviceDefinition) -> &'static GamepadVisuals {
    if device == &STEAM_CONTROLLER {
        return &steam::STEAM_CONTROLLER;
    }
    match device.default_output {
        OutputKind::DualSense => &playstation::DUALSENSE,
        OutputKind::DualSenseEdge => &playstation::DUALSENSE_EDGE,
        OutputKind::DualShock4 => &playstation::DUALSHOCK_4,
        OutputKind::NintendoSwitch2Pro => &nintendo_switch::NINTENDO_SWITCH_2_PRO,
        OutputKind::Xbox360 => &xbox::XBOX_360,
    }
}

impl GamepadVisuals {
    pub(crate) fn touchpad(&self, region: TouchpadRegion) -> &'static str {
        self.touchpads
            .get(region.pad as usize)
            .map_or(navigation::GAMEPAD, |icons| icons[region.side.index()])
    }

    pub(crate) fn button(&self, button: GamepadButton) -> &'static str {
        use GamepadButton::*;

        match button {
            South => self.south,
            East => self.east,
            West => self.west,
            North => self.north,
            DpadUp => self.dpad_up,
            DpadRight => self.dpad_right,
            DpadDown => self.dpad_down,
            DpadLeft => self.dpad_left,
            LeftShoulder => self.left_shoulder,
            RightShoulder => self.right_shoulder,
            LeftTrigger => self.left_trigger,
            RightTrigger => self.right_trigger,
            LeftStick => self.left_stick_press,
            RightStick => self.right_stick_press,
            Back => self.back,
            Start => self.start,
            Guide => self.guide,
            Misc1 => self.misc1,
            Misc2 => self.misc2,
            Misc3 => self.misc3,
            Misc4 => self.misc4,
            Misc5 => self.misc5,
            Misc6 => self.misc6,
            Touchpad => self.touchpad(TouchpadId::First.region(TouchpadSide::Whole)),
            LeftPaddle1 => self.left_paddle1,
            RightPaddle1 => self.right_paddle1,
            LeftPaddle2 => self.left_paddle2,
            RightPaddle2 => self.right_paddle2,
        }
    }
}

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
    use padnorm_i18n::message;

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

/// 将内置图标的白色和近白色前景替换为主题颜色，保留彩色符号。
pub(crate) fn recolor_icon(source: &'static str, foreground: Color) -> svg::Handle {
    recolored_svg(source, &["#FFFFFF", "#ffffff", "#EEF2F6"], foreground)
}

pub(crate) fn button_icon(
    button: GamepadButton,
    device: &DeviceDefinition,
    foreground: Color,
) -> svg::Handle {
    recolor_icon(visuals(device).button(button), foreground)
}
