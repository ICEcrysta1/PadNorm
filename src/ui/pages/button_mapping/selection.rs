//! 映射编辑项的名称与图标，复用设备 SVG 和插件声明的 PNG。

use crate::i18n::message;
use crate::ui::theme::Palette;
use std::io;

use crate::assets::keys::keyboard_mouse;
use crate::assets::keys::playstation;
use crate::assets::keys::system;
use crate::assets::keys::xbox;
use crate::assets::navigation;
use crate::i18n::button_label;
use crate::ui::controls::Icon;
use crate::ui::controls::mapping_svg;
use iced::widget::svg;
use serde::Deserialize;
use serde::de::IntoDeserializer;

use crate::mapping::GamepadButton;
use crate::mapping::Target;
use crate::mapping::TouchpadAction;
use crate::mapping::TouchpadSide;
use crate::mapping::gamepad::Axis;
use crate::mapping::gamepad::PressSource;
use crate::mapping::keyboard::Key as KeyboardKey;
use crate::mapping::mouse::Action as MouseAction;
use crate::mapping::system::Button as SystemButton;
use crate::settings::profile::PluginSlot;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(in crate::ui) enum Selection {
    Button(GamepadButton),
    Touchpad(TouchpadSide),
    LeftStick,
    RightStick,
}

impl Selection {
    pub(super) fn for_device(
        device: &crate::mapping::gamepad::device::models::DeviceDefinition,
    ) -> impl Iterator<Item = Self> + '_ {
        device
            .mapping_buttons()
            .map(Self::Button)
            .chain([Self::LeftStick, Self::RightStick])
            .chain(
                TouchpadSide::ALL
                    .into_iter()
                    .filter(|_| device.has_touchpad())
                    .map(Self::Touchpad),
            )
    }

    pub(super) const fn axis(self) -> Option<Axis> {
        match self {
            Self::LeftStick => Some(Axis::LeftStick),
            Self::RightStick => Some(Axis::RightStick),
            Self::Button(button) => button.trigger_axis(),
            Self::Touchpad(_) => None,
        }
    }

    pub(super) fn plugin_slots(self) -> [Option<PluginSlot>; 2] {
        match self {
            Self::LeftStick | Self::RightStick => [self.axis().map(PluginSlot::Axis), None],
            Self::Button(button) => [
                Some(PluginSlot::Button(button.into())),
                button.trigger_axis().map(PluginSlot::Axis),
            ],
            Self::Touchpad(side) => [
                Some(PluginSlot::Button(PressSource::Touchpad(
                    side,
                    TouchpadAction::Touch,
                ))),
                Some(PluginSlot::Button(PressSource::Touchpad(
                    side,
                    TouchpadAction::Press,
                ))),
            ],
        }
    }

    pub(super) fn is_supported(
        self,
        capabilities: crate::mapping::gamepad::device::models::InputCapabilities,
    ) -> bool {
        match self {
            Self::Button(button) => capabilities.supports(button.into()),
            Self::Touchpad(side) => {
                capabilities.supports(PressSource::Touchpad(side, TouchpadAction::Touch))
            }
            Self::LeftStick | Self::RightStick => {
                self.axis().is_some_and(|axis| capabilities.has_axis(axis))
            }
        }
    }

    pub(super) fn is_face_button(self) -> bool {
        matches!(
            self,
            Self::Button(
                GamepadButton::South
                    | GamepadButton::East
                    | GamepadButton::West
                    | GamepadButton::North
            )
        )
    }

    pub(super) fn parse(name: &str) -> io::Result<Self> {
        let selection: Result<Self, serde::de::value::Error> = match name {
            "left_stick" => Ok(Self::LeftStick),
            "right_stick" => Ok(Self::RightStick),
            "touchpad_left" => Ok(Self::Touchpad(TouchpadSide::Left)),
            "touchpad_right" => Ok(Self::Touchpad(TouchpadSide::Right)),
            "left_stick_press" => Ok(Self::Button(GamepadButton::LeftStick)),
            "right_stick_press" => Ok(Self::Button(GamepadButton::RightStick)),
            _ => GamepadButton::deserialize(name.into_deserializer()).map(Self::Button),
        };
        selection.map_err(io::Error::other)
    }
    pub(super) fn label(
        self,
        device: &crate::mapping::gamepad::device::models::DeviceDefinition,
    ) -> &'static str {
        match self {
            Self::Button(button) => button_label(button, device),
            Self::Touchpad(_) => message::dualsense_touchpad_label(),
            Self::LeftStick => message::mapping_left_stick_label(),
            Self::RightStick => message::mapping_right_stick_label(),
        }
    }

    pub(super) fn icon(
        self,
        palette: Palette,
        device: &crate::mapping::gamepad::device::models::DeviceDefinition,
    ) -> svg::Handle {
        let mapping_svg = |source| mapping_svg(palette, source);
        match self {
            Self::Button(button) => button_icon(palette, button, device),
            Self::Touchpad(TouchpadSide::Left) => {
                mapping_svg(playstation::PLAYSTATION5_TOUCHPAD_PRESS_LEFT)
            }
            Self::Touchpad(TouchpadSide::Right) => {
                mapping_svg(playstation::PLAYSTATION5_TOUCHPAD_PRESS_RIGHT)
            }
            Self::LeftStick if device.is_xbox() => mapping_svg(xbox::XBOX_STICK_TOP_L),
            Self::RightStick if device.is_xbox() => mapping_svg(xbox::XBOX_STICK_TOP_R),
            Self::LeftStick => mapping_svg(playstation::PLAYSTATION_STICK_TOP_L),
            Self::RightStick => mapping_svg(playstation::PLAYSTATION_STICK_TOP_R),
        }
    }
}

pub(super) fn target_icon(
    palette: Palette,
    target: &Target,
    device: &crate::mapping::gamepad::device::models::DeviceDefinition,
    icons: &crate::ui::pages::plugin::ButtonIcons,
) -> Icon {
    if let Target::Plugin { plugin } = target
        && let Some(icon) = icons.get(plugin)
    {
        return Icon::Png(icon.handle.clone());
    }
    builtin_icon(palette, target, device).into()
}

fn builtin_icon(
    palette: Palette,
    target: &Target,
    device: &crate::mapping::gamepad::device::models::DeviceDefinition,
) -> svg::Handle {
    let mapping_svg = |source| mapping_svg(palette, source);
    match target {
        Target::Gamepad { gamepad } if !device.is_xbox() => match gamepad {
            GamepadButton::South => mapping_svg(playstation::PLAYSTATION_BUTTON_COLOR_CROSS),
            GamepadButton::East => mapping_svg(playstation::PLAYSTATION_BUTTON_COLOR_CIRCLE),
            GamepadButton::West => mapping_svg(playstation::PLAYSTATION_BUTTON_COLOR_SQUARE),
            GamepadButton::North => mapping_svg(playstation::PLAYSTATION_BUTTON_COLOR_TRIANGLE),
            GamepadButton::DpadUp => mapping_svg(playstation::PLAYSTATION_DPAD_UP),
            GamepadButton::DpadRight => mapping_svg(playstation::PLAYSTATION_DPAD_RIGHT),
            GamepadButton::DpadDown => mapping_svg(playstation::PLAYSTATION_DPAD_DOWN),
            GamepadButton::DpadLeft => mapping_svg(playstation::PLAYSTATION_DPAD_LEFT),
            GamepadButton::LeftShoulder => {
                mapping_svg(playstation::PLAYSTATION_TRIGGER_L1_ALTERNATIVE)
            }
            GamepadButton::RightShoulder => {
                mapping_svg(playstation::PLAYSTATION_TRIGGER_R1_ALTERNATIVE)
            }
            GamepadButton::LeftTrigger => {
                mapping_svg(playstation::PLAYSTATION_TRIGGER_L2_ALTERNATIVE)
            }
            GamepadButton::RightTrigger => {
                mapping_svg(playstation::PLAYSTATION_TRIGGER_R2_ALTERNATIVE)
            }
            GamepadButton::LeftStick => mapping_svg(playstation::PLAYSTATION_STICK_SIDE_L),
            GamepadButton::RightStick => mapping_svg(playstation::PLAYSTATION_STICK_SIDE_R),
            GamepadButton::Select => mapping_svg(playstation::PLAYSTATION5_BUTTON_CREATE),
            GamepadButton::Start => mapping_svg(playstation::PLAYSTATION5_BUTTON_OPTIONS),
            GamepadButton::Home => mapping_svg(playstation::PLAYSTATION_BUTTON_ANALOG),
            GamepadButton::Microphone => mapping_svg(playstation::PLAYSTATION5_BUTTON_MUTE),
            GamepadButton::TouchpadClick => mapping_svg(playstation::PLAYSTATION5_TOUCHPAD_PRESS),
            GamepadButton::LeftFunction => mapping_svg(playstation::PLAYSTATION5_ELITE_FN_L),
            GamepadButton::RightFunction => mapping_svg(playstation::PLAYSTATION5_ELITE_FN_R),
            GamepadButton::LeftPaddle => mapping_svg(playstation::PLAYSTATION5_ELITE_LB),
            GamepadButton::RightPaddle => mapping_svg(playstation::PLAYSTATION5_ELITE_RB),
        },
        Target::Gamepad { gamepad } => match gamepad {
            GamepadButton::South => mapping_svg(xbox::XBOX_BUTTON_COLOR_A),
            GamepadButton::East => mapping_svg(xbox::XBOX_BUTTON_COLOR_B),
            GamepadButton::West => mapping_svg(xbox::XBOX_BUTTON_COLOR_X),
            GamepadButton::North => mapping_svg(xbox::XBOX_BUTTON_COLOR_Y),
            GamepadButton::DpadUp => mapping_svg(xbox::XBOX_DPAD_UP),
            GamepadButton::DpadRight => mapping_svg(xbox::XBOX_DPAD_RIGHT),
            GamepadButton::DpadDown => mapping_svg(xbox::XBOX_DPAD_DOWN),
            GamepadButton::DpadLeft => mapping_svg(xbox::XBOX_DPAD_LEFT),
            GamepadButton::LeftShoulder => mapping_svg(xbox::XBOX_LB),
            GamepadButton::RightShoulder => mapping_svg(xbox::XBOX_RB),
            GamepadButton::LeftTrigger => mapping_svg(xbox::XBOX_LT),
            GamepadButton::RightTrigger => mapping_svg(xbox::XBOX_RT),
            GamepadButton::LeftStick => mapping_svg(xbox::XBOX_STICK_SIDE_L),
            GamepadButton::RightStick => mapping_svg(xbox::XBOX_STICK_SIDE_R),
            GamepadButton::Select => mapping_svg(xbox::XBOX_BUTTON_VIEW),
            GamepadButton::Start => mapping_svg(xbox::XBOX_BUTTON_MENU),
            GamepadButton::Home => mapping_svg(xbox::XBOX_GUIDE),
            _ => unreachable!("Xbox 只展示其声明的控件"),
        },
        Target::Keyboard { keyboard } => match keyboard {
            KeyboardKey::A => mapping_svg(keyboard_mouse::KEYBOARD_A),
            KeyboardKey::B => mapping_svg(keyboard_mouse::KEYBOARD_B),
            KeyboardKey::C => mapping_svg(keyboard_mouse::KEYBOARD_C),
            KeyboardKey::D => mapping_svg(keyboard_mouse::KEYBOARD_D),
            KeyboardKey::E => mapping_svg(keyboard_mouse::KEYBOARD_E),
            KeyboardKey::F => mapping_svg(keyboard_mouse::KEYBOARD_F),
            KeyboardKey::G => mapping_svg(keyboard_mouse::KEYBOARD_G),
            KeyboardKey::H => mapping_svg(keyboard_mouse::KEYBOARD_H),
            KeyboardKey::I => mapping_svg(keyboard_mouse::KEYBOARD_I),
            KeyboardKey::J => mapping_svg(keyboard_mouse::KEYBOARD_J),
            KeyboardKey::K => mapping_svg(keyboard_mouse::KEYBOARD_K),
            KeyboardKey::L => mapping_svg(keyboard_mouse::KEYBOARD_L),
            KeyboardKey::M => mapping_svg(keyboard_mouse::KEYBOARD_M),
            KeyboardKey::N => mapping_svg(keyboard_mouse::KEYBOARD_N),
            KeyboardKey::O => mapping_svg(keyboard_mouse::KEYBOARD_O),
            KeyboardKey::P => mapping_svg(keyboard_mouse::KEYBOARD_P),
            KeyboardKey::Q => mapping_svg(keyboard_mouse::KEYBOARD_Q),
            KeyboardKey::R => mapping_svg(keyboard_mouse::KEYBOARD_R),
            KeyboardKey::S => mapping_svg(keyboard_mouse::KEYBOARD_S),
            KeyboardKey::T => mapping_svg(keyboard_mouse::KEYBOARD_T),
            KeyboardKey::U => mapping_svg(keyboard_mouse::KEYBOARD_U),
            KeyboardKey::V => mapping_svg(keyboard_mouse::KEYBOARD_V),
            KeyboardKey::W => mapping_svg(keyboard_mouse::KEYBOARD_W),
            KeyboardKey::X => mapping_svg(keyboard_mouse::KEYBOARD_X),
            KeyboardKey::Y => mapping_svg(keyboard_mouse::KEYBOARD_Y),
            KeyboardKey::Z => mapping_svg(keyboard_mouse::KEYBOARD_Z),
            KeyboardKey::Digit0 | KeyboardKey::Numpad0 => mapping_svg(keyboard_mouse::KEYBOARD_0),
            KeyboardKey::Digit1 | KeyboardKey::Numpad1 => mapping_svg(keyboard_mouse::KEYBOARD_1),
            KeyboardKey::Digit2 | KeyboardKey::Numpad2 => mapping_svg(keyboard_mouse::KEYBOARD_2),
            KeyboardKey::Digit3 | KeyboardKey::Numpad3 => mapping_svg(keyboard_mouse::KEYBOARD_3),
            KeyboardKey::Digit4 | KeyboardKey::Numpad4 => mapping_svg(keyboard_mouse::KEYBOARD_4),
            KeyboardKey::Digit5 | KeyboardKey::Numpad5 => mapping_svg(keyboard_mouse::KEYBOARD_5),
            KeyboardKey::Digit6 | KeyboardKey::Numpad6 => mapping_svg(keyboard_mouse::KEYBOARD_6),
            KeyboardKey::Digit7 | KeyboardKey::Numpad7 => mapping_svg(keyboard_mouse::KEYBOARD_7),
            KeyboardKey::Digit8 | KeyboardKey::Numpad8 => mapping_svg(keyboard_mouse::KEYBOARD_8),
            KeyboardKey::Digit9 | KeyboardKey::Numpad9 => mapping_svg(keyboard_mouse::KEYBOARD_9),
            KeyboardKey::F1 => mapping_svg(keyboard_mouse::KEYBOARD_F1),
            KeyboardKey::F2 => mapping_svg(keyboard_mouse::KEYBOARD_F2),
            KeyboardKey::F3 => mapping_svg(keyboard_mouse::KEYBOARD_F3),
            KeyboardKey::F4 => mapping_svg(keyboard_mouse::KEYBOARD_F4),
            KeyboardKey::F5 => mapping_svg(keyboard_mouse::KEYBOARD_F5),
            KeyboardKey::F6 => mapping_svg(keyboard_mouse::KEYBOARD_F6),
            KeyboardKey::F7 => mapping_svg(keyboard_mouse::KEYBOARD_F7),
            KeyboardKey::F8 => mapping_svg(keyboard_mouse::KEYBOARD_F8),
            KeyboardKey::F9 => mapping_svg(keyboard_mouse::KEYBOARD_F9),
            KeyboardKey::F10 => mapping_svg(keyboard_mouse::KEYBOARD_F10),
            KeyboardKey::F11 => mapping_svg(keyboard_mouse::KEYBOARD_F11),
            KeyboardKey::F12 => mapping_svg(keyboard_mouse::KEYBOARD_F12),
            KeyboardKey::Escape => mapping_svg(keyboard_mouse::KEYBOARD_ESCAPE),
            KeyboardKey::PrintScreen => mapping_svg(keyboard_mouse::KEYBOARD_PRINTSCREEN),
            KeyboardKey::ScrollLock => mapping_svg(keyboard_mouse::KEYBOARD_SCROLL_LOCK),
            KeyboardKey::Pause => mapping_svg(keyboard_mouse::KEYBOARD_PAUSE_BREAK),
            KeyboardKey::Minus | KeyboardKey::NumpadSubtract => {
                mapping_svg(keyboard_mouse::KEYBOARD_MINUS)
            }
            KeyboardKey::Equal => mapping_svg(keyboard_mouse::KEYBOARD_EQUALS),
            KeyboardKey::Backspace => mapping_svg(keyboard_mouse::KEYBOARD_BACKSPACE),
            KeyboardKey::Tab => mapping_svg(keyboard_mouse::KEYBOARD_TAB),
            KeyboardKey::BracketLeft => mapping_svg(keyboard_mouse::KEYBOARD_BRACKET_OPEN),
            KeyboardKey::BracketRight => mapping_svg(keyboard_mouse::KEYBOARD_BRACKET_CLOSE),
            KeyboardKey::Backslash => mapping_svg(keyboard_mouse::KEYBOARD_SLASH_BACK),
            KeyboardKey::CapsLock => mapping_svg(keyboard_mouse::KEYBOARD_CAPSLOCK),
            KeyboardKey::Semicolon => mapping_svg(keyboard_mouse::KEYBOARD_SEMICOLON),
            KeyboardKey::Quote => mapping_svg(keyboard_mouse::KEYBOARD_APOSTROPHE),
            KeyboardKey::Enter => mapping_svg(keyboard_mouse::KEYBOARD_ENTER),
            KeyboardKey::ShiftLeft | KeyboardKey::ShiftRight => {
                mapping_svg(keyboard_mouse::KEYBOARD_SHIFT)
            }
            KeyboardKey::Comma => mapping_svg(keyboard_mouse::KEYBOARD_COMMA),
            KeyboardKey::Period | KeyboardKey::NumpadDecimal => {
                mapping_svg(keyboard_mouse::KEYBOARD_PERIOD)
            }
            KeyboardKey::Slash | KeyboardKey::NumpadDivide => {
                mapping_svg(keyboard_mouse::KEYBOARD_SLASH_FORWARD)
            }
            KeyboardKey::ControlLeft | KeyboardKey::ControlRight => {
                mapping_svg(keyboard_mouse::KEYBOARD_CTRL)
            }
            KeyboardKey::MetaLeft | KeyboardKey::MetaRight => {
                mapping_svg(keyboard_mouse::KEYBOARD_WIN)
            }
            KeyboardKey::AltLeft | KeyboardKey::AltRight => {
                mapping_svg(keyboard_mouse::KEYBOARD_ALT)
            }
            KeyboardKey::Space => mapping_svg(keyboard_mouse::KEYBOARD_SPACE),
            KeyboardKey::Insert => mapping_svg(keyboard_mouse::KEYBOARD_INSERT),
            KeyboardKey::Delete => mapping_svg(keyboard_mouse::KEYBOARD_DELETE),
            KeyboardKey::Home => mapping_svg(keyboard_mouse::KEYBOARD_HOME),
            KeyboardKey::End => mapping_svg(keyboard_mouse::KEYBOARD_END),
            KeyboardKey::PageUp => mapping_svg(keyboard_mouse::KEYBOARD_PAGE_UP),
            KeyboardKey::PageDown => mapping_svg(keyboard_mouse::KEYBOARD_PAGE_DOWN),
            KeyboardKey::ArrowUp => mapping_svg(keyboard_mouse::KEYBOARD_ARROW_UP),
            KeyboardKey::ArrowDown => mapping_svg(keyboard_mouse::KEYBOARD_ARROW_DOWN),
            KeyboardKey::ArrowLeft => mapping_svg(keyboard_mouse::KEYBOARD_ARROW_LEFT),
            KeyboardKey::ArrowRight => mapping_svg(keyboard_mouse::KEYBOARD_ARROW_RIGHT),
            KeyboardKey::NumLock => mapping_svg(keyboard_mouse::KEYBOARD_NUMLOCK),
            KeyboardKey::NumpadMultiply => mapping_svg(keyboard_mouse::KEYBOARD_ASTERISK),
            KeyboardKey::NumpadAdd => mapping_svg(keyboard_mouse::KEYBOARD_NUMPAD_PLUS),
            KeyboardKey::NumpadEnter => mapping_svg(keyboard_mouse::KEYBOARD_NUMPAD_ENTER),
            _ => mapping_svg(keyboard_mouse::KEYBOARD),
        },
        Target::Mouse { mouse } => match mouse {
            MouseAction::Left => mapping_svg(keyboard_mouse::MOUSE_LEFT),
            MouseAction::Right => mapping_svg(keyboard_mouse::MOUSE_RIGHT),
            MouseAction::Middle => mapping_svg(keyboard_mouse::MOUSE_SCROLL),
            MouseAction::X1 => mapping_svg(keyboard_mouse::MOUSE_SIDE_BACK),
            MouseAction::X2 => mapping_svg(keyboard_mouse::MOUSE_SIDE_FORWARD),
            MouseAction::WheelUp => mapping_svg(keyboard_mouse::MOUSE_SCROLL_UP),
            MouseAction::WheelDown => mapping_svg(keyboard_mouse::MOUSE_SCROLL_DOWN),
            MouseAction::WheelLeft | MouseAction::WheelRight => {
                mapping_svg(keyboard_mouse::MOUSE_HORIZONTAL)
            }
        },
        Target::Plugin { .. } => mapping_svg(navigation::PLUGIN),
        Target::System { system } => match system {
            SystemButton::Shift0 => mapping_svg(system::SHIFT0),
            SystemButton::Shift1 => mapping_svg(system::SHIFT1),
            SystemButton::Shift2 => mapping_svg(system::SHIFT2),
            SystemButton::Shift3 => mapping_svg(system::SHIFT3),
        },
    }
}

pub(in crate::ui) fn button_icon(
    palette: Palette,
    button: GamepadButton,
    device: &crate::mapping::gamepad::device::models::DeviceDefinition,
) -> svg::Handle {
    builtin_icon(palette, &button.into(), device)
}
