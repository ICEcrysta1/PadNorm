//! 按手柄型号选择轮廓布局、按键图标和名称系列。

use iced_controls::graphics::recolored_svg;
use iced_controls::render::svg_renderer as svg;
use iced_controls::style::Color;
use padnorm_core::mapping::GamepadButton;
use padnorm_core::mapping::TouchpadId;
use padnorm_core::mapping::TouchpadRegion;
use padnorm_core::mapping::TouchpadSide;
use padnorm_core::mapping::gamepad::models;
use padnorm_core::mapping::gamepad::models::DeviceDefinition;

use super::super::nintendo_switch;
use super::super::playstation;
use super::super::steam;
use super::super::xbox;
use crate::assets::navigation;

pub(in crate::assets::keys) enum Family {
    Xbox,
    PlayStation,
    NintendoSwitch,
    Steam,
}

/// 轮廓、布局和按键素材归属同一型号。摇杆按压使用侧视图，轴使用俯视图。
pub(crate) struct GamepadVisuals {
    pub(crate) art: (&'static [u8], &'static str),
    pub(in crate::assets::keys) family: Family,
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
    const MODELS: &[(&DeviceDefinition, &GamepadVisuals)] = &[
        (&models::DUALSHOCK_4, &playstation::DUALSHOCK_4),
        (&models::DUALSENSE, &playstation::DUALSENSE),
        (&models::DUALSENSE_EDGE, &playstation::DUALSENSE_EDGE),
        (
            &models::NINTENDO_SWITCH_PRO,
            &nintendo_switch::NINTENDO_SWITCH_PRO,
        ),
        (
            &models::NINTENDO_SWITCH_2_PRO,
            &nintendo_switch::NINTENDO_SWITCH_2_PRO,
        ),
        (&models::STEAM_CONTROLLER, &steam::STEAM_CONTROLLER),
    ];
    // Xbox 各代和通用手柄共用 Xbox 素材。
    MODELS
        .iter()
        .find_map(|(model, set)| (model.id == device.id).then_some(*set))
        .unwrap_or(&xbox::XBOX_360)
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
