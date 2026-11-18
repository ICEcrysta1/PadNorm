//! 映射编辑项的名称与图标，复用设备 SVG 和插件声明的 PNG。

use std::{
    collections::BTreeMap,
    fmt, io,
    sync::{Arc, Mutex, OnceLock, Weak},
};

use crate::ui::{controls::Icon, theme};
use iced::widget::{image, svg};
use serde::{Deserialize, de::IntoDeserializer};

use crate::mapping::{
    Curve, GamepadButton, Target, TouchpadSide, TriggerOutput, keyboard::Key as KeyboardKey,
    mouse::Action as MouseAction, system::Button as SystemButton,
};

macro_rules! icon {
    ($series:literal, $name:literal) => {{
        static ICON: OnceLock<Mutex<(u64, svg::Handle)>> = OnceLock::new();
        themed_icon(
            include_str!(concat!(
                "../../../devices/assets/",
                $series,
                "/Vector/",
                $name,
                ".svg"
            )),
            &ICON,
        )
    }};
}

/// 只替换内置素材的中性前景，彩色按键和方向提示保持原色。
fn themed_icon(source: &'static str, cache: &OnceLock<Mutex<(u64, svg::Handle)>>) -> svg::Handle {
    let revision = theme::revision();
    let render = || {
        let [red, green, blue, _] = theme::mapping_icon_foreground().into_rgba8();
        let color = format!("#{red:02x}{green:02x}{blue:02x}");
        svg::Handle::from_memory(
            source
                .replace("#FFFFFF", &color)
                .replace("#ffffff", &color)
                .replace("#EEF2F6", &color)
                .into_bytes(),
        )
    };
    let mut icon = cache
        .get_or_init(|| Mutex::new((revision, render())))
        .lock()
        .expect(i18n!(err_theme_access));
    if icon.0 != revision {
        *icon = (revision, render());
    }
    icon.1.clone()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::ui) enum Selection {
    Button(GamepadButton),
    Touchpad(TouchpadSide),
    LeftStick,
    RightStick,
}

impl Selection {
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
    pub(super) fn label(self, device: &crate::devices::gamepad::DeviceDefinition) -> &'static str {
        match self {
            Self::Button(button) => button_label(button, device),
            Self::Touchpad(_) => i18n!(touchpad_label),
            Self::LeftStick => i18n!(left_stick_label),
            Self::RightStick => i18n!(right_stick_label),
        }
    }

    pub(super) fn detail(self, device: &crate::devices::gamepad::DeviceDefinition) -> String {
        match self {
            Self::Touchpad(TouchpadSide::Left) => i18n!(selected_left_region).into(),
            Self::Touchpad(TouchpadSide::Right) => i18n!(selected_right_region).into(),
            Self::LeftStick => i18n!(selected_xy).into(),
            Self::RightStick => i18n!(selected_rxry).into(),
            Self::Button(button) => match (button, device.is_xbox()) {
                (GamepadButton::LeftTrigger, false) => i18n!(selected_l2).into(),
                (GamepadButton::RightTrigger, false) => i18n!(selected_r2).into(),
                (GamepadButton::LeftTrigger, true) => i18n!(selected_lt).into(),
                (GamepadButton::RightTrigger, true) => i18n!(selected_rt).into(),
                _ => i18n!(selected_button, button.index() + 1),
            },
        }
    }

    pub(super) fn icon(self, device: &crate::devices::gamepad::DeviceDefinition) -> svg::Handle {
        match self {
            Self::Button(button) => button_icon(button, device),
            Self::Touchpad(TouchpadSide::Left) => {
                icon!("PlayStation Series", "playstation5_touchpad_press_left")
            }
            Self::Touchpad(TouchpadSide::Right) => {
                icon!("PlayStation Series", "playstation5_touchpad_press_right")
            }
            Self::LeftStick if device.is_xbox() => icon!("Xbox Series", "xbox_stick_top_l"),
            Self::RightStick if device.is_xbox() => icon!("Xbox Series", "xbox_stick_top_r"),
            Self::LeftStick => icon!("PlayStation Series", "playstation_stick_top_l"),
            Self::RightStick => icon!("PlayStation Series", "playstation_stick_top_r"),
        }
    }
}

pub(super) fn button_label(
    button: GamepadButton,
    device: &crate::devices::gamepad::DeviceDefinition,
) -> &'static str {
    match (device.is_xbox(), button) {
        (false, button) => match button {
            GamepadButton::South => i18n!(cross),
            GamepadButton::East => i18n!(circle),
            GamepadButton::West => i18n!(square),
            GamepadButton::North => i18n!(triangle),
            GamepadButton::DpadUp => i18n!(dpad_up),
            GamepadButton::DpadRight => i18n!(dpad_right),
            GamepadButton::DpadDown => i18n!(dpad_down),
            GamepadButton::DpadLeft => i18n!(dpad_left),
            GamepadButton::LeftShoulder => i18n!(l1),
            GamepadButton::RightShoulder => i18n!(r1),
            GamepadButton::LeftTrigger => i18n!(l2),
            GamepadButton::RightTrigger => i18n!(r2),
            GamepadButton::LeftStick => i18n!(l3),
            GamepadButton::RightStick => i18n!(r3),
            GamepadButton::Select => i18n!(create),
            GamepadButton::Start => i18n!(options),
            GamepadButton::Home => i18n!(ps),
            GamepadButton::Microphone => i18n!(mute),
            GamepadButton::TouchpadClick => i18n!(touchpad_press),
            GamepadButton::LeftFunction => i18n!(fn_left),
            GamepadButton::RightFunction => i18n!(fn_right),
            GamepadButton::LeftPaddle => i18n!(rear_left),
            GamepadButton::RightPaddle => i18n!(rear_right),
        },
        (true, button) => match button {
            GamepadButton::South => i18n!(xbox_a),
            GamepadButton::East => i18n!(xbox_b),
            GamepadButton::West => i18n!(xbox_x),
            GamepadButton::North => i18n!(xbox_y),
            GamepadButton::DpadUp => i18n!(dpad_up),
            GamepadButton::DpadRight => i18n!(dpad_right),
            GamepadButton::DpadDown => i18n!(dpad_down),
            GamepadButton::DpadLeft => i18n!(dpad_left),
            GamepadButton::LeftShoulder => i18n!(lb),
            GamepadButton::RightShoulder => i18n!(rb),
            GamepadButton::LeftTrigger => i18n!(lt),
            GamepadButton::RightTrigger => i18n!(rt),
            GamepadButton::LeftStick => i18n!(ls),
            GamepadButton::RightStick => i18n!(rs),
            GamepadButton::Select => i18n!(back),
            GamepadButton::Start => i18n!(start),
            GamepadButton::Home => i18n!(xbox_guide),
            _ => unreachable!("Xbox 只展示其声明的控件"),
        },
    }
}
impl fmt::Display for Target {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gamepad { gamepad } => gamepad.fmt(formatter),
            Self::Keyboard { keyboard } => keyboard.fmt(formatter),
            Self::Mouse { mouse } => mouse.fmt(formatter),
            Self::System { system } => system.fmt(formatter),
            Self::Plugin { plugin } => plugin.fmt(formatter),
        }
    }
}

impl fmt::Display for Curve {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Linear => i18n!(curve_linear),
            Self::EaseIn => i18n!(curve_ease_in),
            Self::EaseOut => i18n!(curve_ease_out),
        })
    }
}

impl fmt::Display for TriggerOutput {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Analog => i18n!(analog_trigger),
            Self::Digital => i18n!(digital_trigger),
        })
    }
}

pub(super) fn target_icon(
    target: Target,
    device: &crate::devices::gamepad::DeviceDefinition,
) -> Icon {
    if let Target::Plugin { plugin } = target
        && let Ok(registry) = crate::plugins::registry()
    {
        #[derive(Default)]
        struct Cache {
            registry: Weak<crate::plugins::Registry>,
            icons: BTreeMap<crate::plugins::ButtonTarget, image::Handle>,
        }
        static ICONS: OnceLock<Mutex<Cache>> = OnceLock::new();
        let mut cache = ICONS
            .get_or_init(Mutex::default)
            .lock()
            .expect("插件图标缓存锁已中毒");
        let current = Arc::downgrade(&registry);
        if !cache.registry.ptr_eq(&current) {
            cache.icons = registry
                .button_targets()
                .iter()
                .filter_map(|&target| {
                    registry.button_icon(target).map(|icon| {
                        (
                            target,
                            image::Handle::from_rgba(icon.width, icon.height, icon.rgba.clone()),
                        )
                    })
                })
                .collect();
            cache.registry = current;
        }
        if let Some(icon) = cache.icons.get(&plugin) {
            return Icon::Png(icon.clone());
        }
    }
    builtin_icon(target, device).into()
}

fn builtin_icon(target: Target, device: &crate::devices::gamepad::DeviceDefinition) -> svg::Handle {
    match target {
        Target::Gamepad { gamepad } if !device.is_xbox() => match gamepad {
            GamepadButton::South => icon!("PlayStation Series", "playstation_button_color_cross"),
            GamepadButton::East => {
                icon!("PlayStation Series", "playstation_button_color_circle")
            }
            GamepadButton::West => {
                icon!("PlayStation Series", "playstation_button_color_square")
            }
            GamepadButton::North => {
                icon!("PlayStation Series", "playstation_button_color_triangle")
            }
            GamepadButton::DpadUp => icon!("PlayStation Series", "playstation_dpad_up"),
            GamepadButton::DpadRight => icon!("PlayStation Series", "playstation_dpad_right"),
            GamepadButton::DpadDown => icon!("PlayStation Series", "playstation_dpad_down"),
            GamepadButton::DpadLeft => icon!("PlayStation Series", "playstation_dpad_left"),
            GamepadButton::LeftShoulder => {
                icon!("PlayStation Series", "playstation_trigger_l1_alternative")
            }
            GamepadButton::RightShoulder => {
                icon!("PlayStation Series", "playstation_trigger_r1_alternative")
            }
            GamepadButton::LeftTrigger => {
                icon!("PlayStation Series", "playstation_trigger_l2_alternative")
            }
            GamepadButton::RightTrigger => {
                icon!("PlayStation Series", "playstation_trigger_r2_alternative")
            }
            GamepadButton::LeftStick => icon!("PlayStation Series", "playstation_stick_side_l"),
            GamepadButton::RightStick => icon!("PlayStation Series", "playstation_stick_side_r"),
            GamepadButton::Select => icon!("PlayStation Series", "playstation5_button_create"),
            GamepadButton::Start => icon!("PlayStation Series", "playstation5_button_options"),
            GamepadButton::Home => icon!("PlayStation Series", "playstation_button_analog"),
            GamepadButton::Microphone => icon!("PlayStation Series", "playstation5_button_mute"),
            GamepadButton::TouchpadClick => {
                icon!("PlayStation Series", "playstation5_touchpad_press")
            }
            GamepadButton::LeftFunction => icon!("PlayStation Series", "playstation5_elite_fn_l"),
            GamepadButton::RightFunction => icon!("PlayStation Series", "playstation5_elite_fn_r"),
            GamepadButton::LeftPaddle => icon!("PlayStation Series", "playstation5_elite_lb"),
            GamepadButton::RightPaddle => icon!("PlayStation Series", "playstation5_elite_rb"),
        },
        Target::Gamepad { gamepad } => match gamepad {
            GamepadButton::South => icon!("Xbox Series", "xbox_button_color_a"),
            GamepadButton::East => icon!("Xbox Series", "xbox_button_color_b"),
            GamepadButton::West => icon!("Xbox Series", "xbox_button_color_x"),
            GamepadButton::North => icon!("Xbox Series", "xbox_button_color_y"),
            GamepadButton::DpadUp => icon!("Xbox Series", "xbox_dpad_up"),
            GamepadButton::DpadRight => icon!("Xbox Series", "xbox_dpad_right"),
            GamepadButton::DpadDown => icon!("Xbox Series", "xbox_dpad_down"),
            GamepadButton::DpadLeft => icon!("Xbox Series", "xbox_dpad_left"),
            GamepadButton::LeftShoulder => icon!("Xbox Series", "xbox_lb"),
            GamepadButton::RightShoulder => icon!("Xbox Series", "xbox_rb"),
            GamepadButton::LeftTrigger => icon!("Xbox Series", "xbox_lt"),
            GamepadButton::RightTrigger => icon!("Xbox Series", "xbox_rt"),
            GamepadButton::LeftStick => icon!("Xbox Series", "xbox_stick_side_l"),
            GamepadButton::RightStick => icon!("Xbox Series", "xbox_stick_side_r"),
            GamepadButton::Select => icon!("Xbox Series", "xbox_button_view"),
            GamepadButton::Start => icon!("Xbox Series", "xbox_button_menu"),
            GamepadButton::Home => icon!("Xbox Series", "xbox_guide"),
            _ => unreachable!("Xbox 只展示其声明的控件"),
        },
        Target::Keyboard { keyboard } => match keyboard {
            KeyboardKey::A => icon!("Keyboard & Mouse", "keyboard_a"),
            KeyboardKey::B => icon!("Keyboard & Mouse", "keyboard_b"),
            KeyboardKey::C => icon!("Keyboard & Mouse", "keyboard_c"),
            KeyboardKey::D => icon!("Keyboard & Mouse", "keyboard_d"),
            KeyboardKey::E => icon!("Keyboard & Mouse", "keyboard_e"),
            KeyboardKey::F => icon!("Keyboard & Mouse", "keyboard_f"),
            KeyboardKey::G => icon!("Keyboard & Mouse", "keyboard_g"),
            KeyboardKey::H => icon!("Keyboard & Mouse", "keyboard_h"),
            KeyboardKey::I => icon!("Keyboard & Mouse", "keyboard_i"),
            KeyboardKey::J => icon!("Keyboard & Mouse", "keyboard_j"),
            KeyboardKey::K => icon!("Keyboard & Mouse", "keyboard_k"),
            KeyboardKey::L => icon!("Keyboard & Mouse", "keyboard_l"),
            KeyboardKey::M => icon!("Keyboard & Mouse", "keyboard_m"),
            KeyboardKey::N => icon!("Keyboard & Mouse", "keyboard_n"),
            KeyboardKey::O => icon!("Keyboard & Mouse", "keyboard_o"),
            KeyboardKey::P => icon!("Keyboard & Mouse", "keyboard_p"),
            KeyboardKey::Q => icon!("Keyboard & Mouse", "keyboard_q"),
            KeyboardKey::R => icon!("Keyboard & Mouse", "keyboard_r"),
            KeyboardKey::S => icon!("Keyboard & Mouse", "keyboard_s"),
            KeyboardKey::T => icon!("Keyboard & Mouse", "keyboard_t"),
            KeyboardKey::U => icon!("Keyboard & Mouse", "keyboard_u"),
            KeyboardKey::V => icon!("Keyboard & Mouse", "keyboard_v"),
            KeyboardKey::W => icon!("Keyboard & Mouse", "keyboard_w"),
            KeyboardKey::X => icon!("Keyboard & Mouse", "keyboard_x"),
            KeyboardKey::Y => icon!("Keyboard & Mouse", "keyboard_y"),
            KeyboardKey::Z => icon!("Keyboard & Mouse", "keyboard_z"),
            KeyboardKey::Digit0 | KeyboardKey::Numpad0 => icon!("Keyboard & Mouse", "keyboard_0"),
            KeyboardKey::Digit1 | KeyboardKey::Numpad1 => icon!("Keyboard & Mouse", "keyboard_1"),
            KeyboardKey::Digit2 | KeyboardKey::Numpad2 => icon!("Keyboard & Mouse", "keyboard_2"),
            KeyboardKey::Digit3 | KeyboardKey::Numpad3 => icon!("Keyboard & Mouse", "keyboard_3"),
            KeyboardKey::Digit4 | KeyboardKey::Numpad4 => icon!("Keyboard & Mouse", "keyboard_4"),
            KeyboardKey::Digit5 | KeyboardKey::Numpad5 => icon!("Keyboard & Mouse", "keyboard_5"),
            KeyboardKey::Digit6 | KeyboardKey::Numpad6 => icon!("Keyboard & Mouse", "keyboard_6"),
            KeyboardKey::Digit7 | KeyboardKey::Numpad7 => icon!("Keyboard & Mouse", "keyboard_7"),
            KeyboardKey::Digit8 | KeyboardKey::Numpad8 => icon!("Keyboard & Mouse", "keyboard_8"),
            KeyboardKey::Digit9 | KeyboardKey::Numpad9 => icon!("Keyboard & Mouse", "keyboard_9"),
            KeyboardKey::F1 => icon!("Keyboard & Mouse", "keyboard_f1"),
            KeyboardKey::F2 => icon!("Keyboard & Mouse", "keyboard_f2"),
            KeyboardKey::F3 => icon!("Keyboard & Mouse", "keyboard_f3"),
            KeyboardKey::F4 => icon!("Keyboard & Mouse", "keyboard_f4"),
            KeyboardKey::F5 => icon!("Keyboard & Mouse", "keyboard_f5"),
            KeyboardKey::F6 => icon!("Keyboard & Mouse", "keyboard_f6"),
            KeyboardKey::F7 => icon!("Keyboard & Mouse", "keyboard_f7"),
            KeyboardKey::F8 => icon!("Keyboard & Mouse", "keyboard_f8"),
            KeyboardKey::F9 => icon!("Keyboard & Mouse", "keyboard_f9"),
            KeyboardKey::F10 => icon!("Keyboard & Mouse", "keyboard_f10"),
            KeyboardKey::F11 => icon!("Keyboard & Mouse", "keyboard_f11"),
            KeyboardKey::F12 => icon!("Keyboard & Mouse", "keyboard_f12"),
            KeyboardKey::Escape => icon!("Keyboard & Mouse", "keyboard_escape"),
            KeyboardKey::PrintScreen => icon!("Keyboard & Mouse", "keyboard_printscreen"),
            KeyboardKey::ScrollLock => icon!("Keyboard & Mouse", "keyboard_scroll_lock"),
            KeyboardKey::Pause => icon!("Keyboard & Mouse", "keyboard_pause_break"),
            KeyboardKey::Minus | KeyboardKey::NumpadSubtract => {
                icon!("Keyboard & Mouse", "keyboard_minus")
            }
            KeyboardKey::Equal => icon!("Keyboard & Mouse", "keyboard_equals"),
            KeyboardKey::Backspace => icon!("Keyboard & Mouse", "keyboard_backspace"),
            KeyboardKey::Tab => icon!("Keyboard & Mouse", "keyboard_tab"),
            KeyboardKey::BracketLeft => icon!("Keyboard & Mouse", "keyboard_bracket_open"),
            KeyboardKey::BracketRight => icon!("Keyboard & Mouse", "keyboard_bracket_close"),
            KeyboardKey::Backslash => icon!("Keyboard & Mouse", "keyboard_slash_back"),
            KeyboardKey::CapsLock => icon!("Keyboard & Mouse", "keyboard_capslock"),
            KeyboardKey::Semicolon => icon!("Keyboard & Mouse", "keyboard_semicolon"),
            KeyboardKey::Quote => icon!("Keyboard & Mouse", "keyboard_apostrophe"),
            KeyboardKey::Enter => icon!("Keyboard & Mouse", "keyboard_enter"),
            KeyboardKey::ShiftLeft | KeyboardKey::ShiftRight => {
                icon!("Keyboard & Mouse", "keyboard_shift")
            }
            KeyboardKey::Comma => icon!("Keyboard & Mouse", "keyboard_comma"),
            KeyboardKey::Period | KeyboardKey::NumpadDecimal => {
                icon!("Keyboard & Mouse", "keyboard_period")
            }
            KeyboardKey::Slash | KeyboardKey::NumpadDivide => {
                icon!("Keyboard & Mouse", "keyboard_slash_forward")
            }
            KeyboardKey::ControlLeft | KeyboardKey::ControlRight => {
                icon!("Keyboard & Mouse", "keyboard_ctrl")
            }
            KeyboardKey::MetaLeft | KeyboardKey::MetaRight => {
                icon!("Keyboard & Mouse", "keyboard_win")
            }
            KeyboardKey::AltLeft | KeyboardKey::AltRight => {
                icon!("Keyboard & Mouse", "keyboard_alt")
            }
            KeyboardKey::Space => icon!("Keyboard & Mouse", "keyboard_space"),
            KeyboardKey::Insert => icon!("Keyboard & Mouse", "keyboard_insert"),
            KeyboardKey::Delete => icon!("Keyboard & Mouse", "keyboard_delete"),
            KeyboardKey::Home => icon!("Keyboard & Mouse", "keyboard_home"),
            KeyboardKey::End => icon!("Keyboard & Mouse", "keyboard_end"),
            KeyboardKey::PageUp => icon!("Keyboard & Mouse", "keyboard_page_up"),
            KeyboardKey::PageDown => icon!("Keyboard & Mouse", "keyboard_page_down"),
            KeyboardKey::ArrowUp => icon!("Keyboard & Mouse", "keyboard_arrow_up"),
            KeyboardKey::ArrowDown => icon!("Keyboard & Mouse", "keyboard_arrow_down"),
            KeyboardKey::ArrowLeft => icon!("Keyboard & Mouse", "keyboard_arrow_left"),
            KeyboardKey::ArrowRight => icon!("Keyboard & Mouse", "keyboard_arrow_right"),
            KeyboardKey::NumLock => icon!("Keyboard & Mouse", "keyboard_numlock"),
            KeyboardKey::NumpadMultiply => icon!("Keyboard & Mouse", "keyboard_asterisk"),
            KeyboardKey::NumpadAdd => icon!("Keyboard & Mouse", "keyboard_numpad_plus"),
            KeyboardKey::NumpadEnter => icon!("Keyboard & Mouse", "keyboard_numpad_enter"),
            _ => icon!("Keyboard & Mouse", "keyboard"),
        },
        Target::Mouse { mouse } => match mouse {
            MouseAction::Left => icon!("Keyboard & Mouse", "mouse_left"),
            MouseAction::Right => icon!("Keyboard & Mouse", "mouse_right"),
            MouseAction::Middle => icon!("Keyboard & Mouse", "mouse_scroll"),
            MouseAction::X1 => icon!("Keyboard & Mouse", "mouse_side_back"),
            MouseAction::X2 => icon!("Keyboard & Mouse", "mouse_side_forward"),
            MouseAction::WheelUp => icon!("Keyboard & Mouse", "mouse_scroll_up"),
            MouseAction::WheelDown => icon!("Keyboard & Mouse", "mouse_scroll_down"),
            MouseAction::WheelLeft | MouseAction::WheelRight => {
                icon!("Keyboard & Mouse", "mouse_horizontal")
            }
        },
        Target::Plugin { .. } => {
            static ICON: OnceLock<Mutex<(u64, svg::Handle)>> = OnceLock::new();
            themed_icon(include_str!("../../assets/plugin.svg"), &ICON)
        }
        Target::System { system } => match system {
            SystemButton::Shift0 => icon!("System", "shift0"),
            SystemButton::Shift1 => icon!("System", "shift1"),
            SystemButton::Shift2 => icon!("System", "shift2"),
            SystemButton::Shift3 => icon!("System", "shift3"),
        },
    }
}

pub(in crate::ui) fn button_icon(
    button: GamepadButton,
    device: &crate::devices::gamepad::DeviceDefinition,
) -> svg::Handle {
    builtin_icon(button.into(), device)
}
