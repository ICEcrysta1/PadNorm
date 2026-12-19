//! 由输入型号或映射输出选择按键、摇杆和触摸板图标。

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

use super::super::nintendo_switch;
use super::super::playstation;
use super::super::steam;
use super::super::xbox;
use crate::assets::navigation;

/// 所有模式按同一组抽象控件取图，按压使用摇杆侧视图，轴使用俯视图。
pub(crate) struct GamepadVisuals {
    pub(in crate::assets::keys) south: &'static str,
    pub(in crate::assets::keys) east: &'static str,
    pub(in crate::assets::keys) west: &'static str,
    pub(in crate::assets::keys) north: &'static str,
    pub(in crate::assets::keys) dpad_up: &'static str,
    pub(in crate::assets::keys) dpad_right: &'static str,
    pub(in crate::assets::keys) dpad_down: &'static str,
    pub(in crate::assets::keys) dpad_left: &'static str,
    pub(in crate::assets::keys) left_shoulder: &'static str,
    pub(in crate::assets::keys) right_shoulder: &'static str,
    pub(in crate::assets::keys) left_trigger: &'static str,
    pub(in crate::assets::keys) right_trigger: &'static str,
    pub(in crate::assets::keys) left_stick_press: &'static str,
    pub(in crate::assets::keys) right_stick_press: &'static str,
    pub(crate) left_stick: &'static str,
    pub(crate) right_stick: &'static str,
    pub(in crate::assets::keys) back: &'static str,
    pub(in crate::assets::keys) start: &'static str,
    pub(in crate::assets::keys) guide: &'static str,
    pub(in crate::assets::keys) misc1: &'static str,
    pub(in crate::assets::keys) misc2: &'static str,
    pub(in crate::assets::keys) misc3: &'static str,
    pub(in crate::assets::keys) misc4: &'static str,
    pub(in crate::assets::keys) misc5: &'static str,
    pub(in crate::assets::keys) misc6: &'static str,
    /// 各实体板的图标按 TouchpadSide 的索引排列。
    pub(in crate::assets::keys) touchpads: &'static [[&'static str; 3]],
    pub(in crate::assets::keys) left_paddle1: &'static str,
    pub(in crate::assets::keys) right_paddle1: &'static str,
    pub(in crate::assets::keys) left_paddle2: &'static str,
    pub(in crate::assets::keys) right_paddle2: &'static str,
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
