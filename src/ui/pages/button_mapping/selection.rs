//! 映射编辑项的名称与图标，复用设备 SVG 和插件声明的 PNG。

use std::{
    collections::BTreeMap,
    fmt, io,
    sync::{Arc, Mutex, OnceLock, Weak},
};

use crate::assets::{
    keys::{keyboard_mouse, playstation, system, xbox},
    navigation,
};
use crate::ui::{controls::Icon, theme};
use iced::widget::{image, svg};
use serde::{Deserialize, de::IntoDeserializer};

use crate::mapping::{
    Curve, GamepadButton, Target, TouchpadSide, TriggerOutput, keyboard::Key as KeyboardKey,
    mouse::Action as MouseAction, system::Button as SystemButton,
};

macro_rules! icon {
    ($source:path) => {{
        static ICON: OnceLock<Mutex<(u64, svg::Handle)>> = OnceLock::new();
        themed_icon($source, &ICON)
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
    pub(super) fn label(
        self,
        device: &crate::mapping::gamepad::device::models::DeviceDefinition,
    ) -> &'static str {
        match self {
            Self::Button(button) => button_label(button, device),
            Self::Touchpad(_) => i18n!(dualsense_touchpad_label),
            Self::LeftStick => i18n!(mapping_left_stick_label),
            Self::RightStick => i18n!(mapping_right_stick_label),
        }
    }

    pub(super) fn detail(
        self,
        device: &crate::mapping::gamepad::device::models::DeviceDefinition,
    ) -> String {
        match self {
            Self::Touchpad(TouchpadSide::Left) => i18n!(dualsense_selected_left_region).into(),
            Self::Touchpad(TouchpadSide::Right) => i18n!(dualsense_selected_right_region).into(),
            Self::LeftStick => i18n!(mapping_selected_xy).into(),
            Self::RightStick => i18n!(mapping_selected_rxry).into(),
            Self::Button(button) => match (button, device.is_xbox()) {
                (GamepadButton::LeftTrigger, false) => i18n!(dualsense_selected_l2).into(),
                (GamepadButton::RightTrigger, false) => i18n!(dualsense_selected_r2).into(),
                (GamepadButton::LeftTrigger, true) => i18n!(xbox_selected_lt).into(),
                (GamepadButton::RightTrigger, true) => i18n!(xbox_selected_rt).into(),
                _ => i18n!(mapping_selected_button, button.index() + 1),
            },
        }
    }

    pub(super) fn icon(
        self,
        device: &crate::mapping::gamepad::device::models::DeviceDefinition,
    ) -> svg::Handle {
        match self {
            Self::Button(button) => button_icon(button, device),
            Self::Touchpad(TouchpadSide::Left) => {
                icon!(playstation::PLAYSTATION5_TOUCHPAD_PRESS_LEFT)
            }
            Self::Touchpad(TouchpadSide::Right) => {
                icon!(playstation::PLAYSTATION5_TOUCHPAD_PRESS_RIGHT)
            }
            Self::LeftStick if device.is_xbox() => icon!(xbox::XBOX_STICK_TOP_L),
            Self::RightStick if device.is_xbox() => icon!(xbox::XBOX_STICK_TOP_R),
            Self::LeftStick => icon!(playstation::PLAYSTATION_STICK_TOP_L),
            Self::RightStick => icon!(playstation::PLAYSTATION_STICK_TOP_R),
        }
    }
}

pub(in crate::ui) fn button_label(
    button: GamepadButton,
    device: &crate::mapping::gamepad::device::models::DeviceDefinition,
) -> &'static str {
    match (device.is_xbox(), button) {
        (false, button) => match button {
            GamepadButton::South => i18n!(dualsense_cross),
            GamepadButton::East => i18n!(dualsense_circle),
            GamepadButton::West => i18n!(dualsense_square),
            GamepadButton::North => i18n!(dualsense_triangle),
            GamepadButton::DpadUp => i18n!(mapping_dpad_up),
            GamepadButton::DpadRight => i18n!(mapping_dpad_right),
            GamepadButton::DpadDown => i18n!(mapping_dpad_down),
            GamepadButton::DpadLeft => i18n!(mapping_dpad_left),
            GamepadButton::LeftShoulder => i18n!(dualsense_l1),
            GamepadButton::RightShoulder => i18n!(dualsense_r1),
            GamepadButton::LeftTrigger => i18n!(dualsense_l2),
            GamepadButton::RightTrigger => i18n!(dualsense_r2),
            GamepadButton::LeftStick => i18n!(dualsense_l3),
            GamepadButton::RightStick => i18n!(dualsense_r3),
            GamepadButton::Select => i18n!(dualsense_create),
            GamepadButton::Start => i18n!(dualsense_options),
            GamepadButton::Home => i18n!(dualsense_ps),
            GamepadButton::Microphone => i18n!(dualsense_mute),
            GamepadButton::TouchpadClick => i18n!(dualsense_touchpad_press),
            GamepadButton::LeftFunction => i18n!(dualsense_fn_left),
            GamepadButton::RightFunction => i18n!(dualsense_fn_right),
            GamepadButton::LeftPaddle => i18n!(dualsense_rear_left),
            GamepadButton::RightPaddle => i18n!(dualsense_rear_right),
        },
        (true, button) => match button {
            GamepadButton::South => i18n!(xbox_a),
            GamepadButton::East => i18n!(xbox_b),
            GamepadButton::West => i18n!(xbox_x),
            GamepadButton::North => i18n!(xbox_y),
            GamepadButton::DpadUp => i18n!(mapping_dpad_up),
            GamepadButton::DpadRight => i18n!(mapping_dpad_right),
            GamepadButton::DpadDown => i18n!(mapping_dpad_down),
            GamepadButton::DpadLeft => i18n!(mapping_dpad_left),
            GamepadButton::LeftShoulder => i18n!(xbox_lb),
            GamepadButton::RightShoulder => i18n!(xbox_rb),
            GamepadButton::LeftTrigger => i18n!(xbox_lt),
            GamepadButton::RightTrigger => i18n!(xbox_rt),
            GamepadButton::LeftStick => i18n!(xbox_ls),
            GamepadButton::RightStick => i18n!(xbox_rs),
            GamepadButton::Select => i18n!(xbox_back),
            GamepadButton::Start => i18n!(xbox_start),
            GamepadButton::Home => i18n!(xbox_guide),
            _ => unreachable!("Xbox 只展示其声明的控件"),
        },
    }
}
impl fmt::Display for Curve {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Linear => i18n!(mapping_curve_linear),
            Self::EaseIn => i18n!(mapping_curve_ease_in),
            Self::EaseOut => i18n!(mapping_curve_ease_out),
            Self::Custom => i18n!(mapping_curve_custom),
        })
    }
}

impl fmt::Display for TriggerOutput {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Analog => i18n!(mapping_analog_trigger),
            Self::Digital => i18n!(mapping_digital_trigger),
        })
    }
}

pub(super) fn target_icon(
    target: Target,
    device: &crate::mapping::gamepad::device::models::DeviceDefinition,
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

fn builtin_icon(
    target: Target,
    device: &crate::mapping::gamepad::device::models::DeviceDefinition,
) -> svg::Handle {
    match target {
        Target::Gamepad { gamepad } if !device.is_xbox() => match gamepad {
            GamepadButton::South => icon!(playstation::PLAYSTATION_BUTTON_COLOR_CROSS),
            GamepadButton::East => {
                icon!(playstation::PLAYSTATION_BUTTON_COLOR_CIRCLE)
            }
            GamepadButton::West => {
                icon!(playstation::PLAYSTATION_BUTTON_COLOR_SQUARE)
            }
            GamepadButton::North => {
                icon!(playstation::PLAYSTATION_BUTTON_COLOR_TRIANGLE)
            }
            GamepadButton::DpadUp => icon!(playstation::PLAYSTATION_DPAD_UP),
            GamepadButton::DpadRight => icon!(playstation::PLAYSTATION_DPAD_RIGHT),
            GamepadButton::DpadDown => icon!(playstation::PLAYSTATION_DPAD_DOWN),
            GamepadButton::DpadLeft => icon!(playstation::PLAYSTATION_DPAD_LEFT),
            GamepadButton::LeftShoulder => {
                icon!(playstation::PLAYSTATION_TRIGGER_L1_ALTERNATIVE)
            }
            GamepadButton::RightShoulder => {
                icon!(playstation::PLAYSTATION_TRIGGER_R1_ALTERNATIVE)
            }
            GamepadButton::LeftTrigger => {
                icon!(playstation::PLAYSTATION_TRIGGER_L2_ALTERNATIVE)
            }
            GamepadButton::RightTrigger => {
                icon!(playstation::PLAYSTATION_TRIGGER_R2_ALTERNATIVE)
            }
            GamepadButton::LeftStick => icon!(playstation::PLAYSTATION_STICK_SIDE_L),
            GamepadButton::RightStick => icon!(playstation::PLAYSTATION_STICK_SIDE_R),
            GamepadButton::Select => icon!(playstation::PLAYSTATION5_BUTTON_CREATE),
            GamepadButton::Start => icon!(playstation::PLAYSTATION5_BUTTON_OPTIONS),
            GamepadButton::Home => icon!(playstation::PLAYSTATION_BUTTON_ANALOG),
            GamepadButton::Microphone => icon!(playstation::PLAYSTATION5_BUTTON_MUTE),
            GamepadButton::TouchpadClick => {
                icon!(playstation::PLAYSTATION5_TOUCHPAD_PRESS)
            }
            GamepadButton::LeftFunction => icon!(playstation::PLAYSTATION5_ELITE_FN_L),
            GamepadButton::RightFunction => icon!(playstation::PLAYSTATION5_ELITE_FN_R),
            GamepadButton::LeftPaddle => icon!(playstation::PLAYSTATION5_ELITE_LB),
            GamepadButton::RightPaddle => icon!(playstation::PLAYSTATION5_ELITE_RB),
        },
        Target::Gamepad { gamepad } => match gamepad {
            GamepadButton::South => icon!(xbox::XBOX_BUTTON_COLOR_A),
            GamepadButton::East => icon!(xbox::XBOX_BUTTON_COLOR_B),
            GamepadButton::West => icon!(xbox::XBOX_BUTTON_COLOR_X),
            GamepadButton::North => icon!(xbox::XBOX_BUTTON_COLOR_Y),
            GamepadButton::DpadUp => icon!(xbox::XBOX_DPAD_UP),
            GamepadButton::DpadRight => icon!(xbox::XBOX_DPAD_RIGHT),
            GamepadButton::DpadDown => icon!(xbox::XBOX_DPAD_DOWN),
            GamepadButton::DpadLeft => icon!(xbox::XBOX_DPAD_LEFT),
            GamepadButton::LeftShoulder => icon!(xbox::XBOX_LB),
            GamepadButton::RightShoulder => icon!(xbox::XBOX_RB),
            GamepadButton::LeftTrigger => icon!(xbox::XBOX_LT),
            GamepadButton::RightTrigger => icon!(xbox::XBOX_RT),
            GamepadButton::LeftStick => icon!(xbox::XBOX_STICK_SIDE_L),
            GamepadButton::RightStick => icon!(xbox::XBOX_STICK_SIDE_R),
            GamepadButton::Select => icon!(xbox::XBOX_BUTTON_VIEW),
            GamepadButton::Start => icon!(xbox::XBOX_BUTTON_MENU),
            GamepadButton::Home => icon!(xbox::XBOX_GUIDE),
            _ => unreachable!("Xbox 只展示其声明的控件"),
        },
        Target::Keyboard { keyboard } => match keyboard {
            KeyboardKey::A => icon!(keyboard_mouse::KEYBOARD_A),
            KeyboardKey::B => icon!(keyboard_mouse::KEYBOARD_B),
            KeyboardKey::C => icon!(keyboard_mouse::KEYBOARD_C),
            KeyboardKey::D => icon!(keyboard_mouse::KEYBOARD_D),
            KeyboardKey::E => icon!(keyboard_mouse::KEYBOARD_E),
            KeyboardKey::F => icon!(keyboard_mouse::KEYBOARD_F),
            KeyboardKey::G => icon!(keyboard_mouse::KEYBOARD_G),
            KeyboardKey::H => icon!(keyboard_mouse::KEYBOARD_H),
            KeyboardKey::I => icon!(keyboard_mouse::KEYBOARD_I),
            KeyboardKey::J => icon!(keyboard_mouse::KEYBOARD_J),
            KeyboardKey::K => icon!(keyboard_mouse::KEYBOARD_K),
            KeyboardKey::L => icon!(keyboard_mouse::KEYBOARD_L),
            KeyboardKey::M => icon!(keyboard_mouse::KEYBOARD_M),
            KeyboardKey::N => icon!(keyboard_mouse::KEYBOARD_N),
            KeyboardKey::O => icon!(keyboard_mouse::KEYBOARD_O),
            KeyboardKey::P => icon!(keyboard_mouse::KEYBOARD_P),
            KeyboardKey::Q => icon!(keyboard_mouse::KEYBOARD_Q),
            KeyboardKey::R => icon!(keyboard_mouse::KEYBOARD_R),
            KeyboardKey::S => icon!(keyboard_mouse::KEYBOARD_S),
            KeyboardKey::T => icon!(keyboard_mouse::KEYBOARD_T),
            KeyboardKey::U => icon!(keyboard_mouse::KEYBOARD_U),
            KeyboardKey::V => icon!(keyboard_mouse::KEYBOARD_V),
            KeyboardKey::W => icon!(keyboard_mouse::KEYBOARD_W),
            KeyboardKey::X => icon!(keyboard_mouse::KEYBOARD_X),
            KeyboardKey::Y => icon!(keyboard_mouse::KEYBOARD_Y),
            KeyboardKey::Z => icon!(keyboard_mouse::KEYBOARD_Z),
            KeyboardKey::Digit0 | KeyboardKey::Numpad0 => icon!(keyboard_mouse::KEYBOARD_0),
            KeyboardKey::Digit1 | KeyboardKey::Numpad1 => icon!(keyboard_mouse::KEYBOARD_1),
            KeyboardKey::Digit2 | KeyboardKey::Numpad2 => icon!(keyboard_mouse::KEYBOARD_2),
            KeyboardKey::Digit3 | KeyboardKey::Numpad3 => icon!(keyboard_mouse::KEYBOARD_3),
            KeyboardKey::Digit4 | KeyboardKey::Numpad4 => icon!(keyboard_mouse::KEYBOARD_4),
            KeyboardKey::Digit5 | KeyboardKey::Numpad5 => icon!(keyboard_mouse::KEYBOARD_5),
            KeyboardKey::Digit6 | KeyboardKey::Numpad6 => icon!(keyboard_mouse::KEYBOARD_6),
            KeyboardKey::Digit7 | KeyboardKey::Numpad7 => icon!(keyboard_mouse::KEYBOARD_7),
            KeyboardKey::Digit8 | KeyboardKey::Numpad8 => icon!(keyboard_mouse::KEYBOARD_8),
            KeyboardKey::Digit9 | KeyboardKey::Numpad9 => icon!(keyboard_mouse::KEYBOARD_9),
            KeyboardKey::F1 => icon!(keyboard_mouse::KEYBOARD_F1),
            KeyboardKey::F2 => icon!(keyboard_mouse::KEYBOARD_F2),
            KeyboardKey::F3 => icon!(keyboard_mouse::KEYBOARD_F3),
            KeyboardKey::F4 => icon!(keyboard_mouse::KEYBOARD_F4),
            KeyboardKey::F5 => icon!(keyboard_mouse::KEYBOARD_F5),
            KeyboardKey::F6 => icon!(keyboard_mouse::KEYBOARD_F6),
            KeyboardKey::F7 => icon!(keyboard_mouse::KEYBOARD_F7),
            KeyboardKey::F8 => icon!(keyboard_mouse::KEYBOARD_F8),
            KeyboardKey::F9 => icon!(keyboard_mouse::KEYBOARD_F9),
            KeyboardKey::F10 => icon!(keyboard_mouse::KEYBOARD_F10),
            KeyboardKey::F11 => icon!(keyboard_mouse::KEYBOARD_F11),
            KeyboardKey::F12 => icon!(keyboard_mouse::KEYBOARD_F12),
            KeyboardKey::Escape => icon!(keyboard_mouse::KEYBOARD_ESCAPE),
            KeyboardKey::PrintScreen => icon!(keyboard_mouse::KEYBOARD_PRINTSCREEN),
            KeyboardKey::ScrollLock => icon!(keyboard_mouse::KEYBOARD_SCROLL_LOCK),
            KeyboardKey::Pause => icon!(keyboard_mouse::KEYBOARD_PAUSE_BREAK),
            KeyboardKey::Minus | KeyboardKey::NumpadSubtract => {
                icon!(keyboard_mouse::KEYBOARD_MINUS)
            }
            KeyboardKey::Equal => icon!(keyboard_mouse::KEYBOARD_EQUALS),
            KeyboardKey::Backspace => icon!(keyboard_mouse::KEYBOARD_BACKSPACE),
            KeyboardKey::Tab => icon!(keyboard_mouse::KEYBOARD_TAB),
            KeyboardKey::BracketLeft => icon!(keyboard_mouse::KEYBOARD_BRACKET_OPEN),
            KeyboardKey::BracketRight => icon!(keyboard_mouse::KEYBOARD_BRACKET_CLOSE),
            KeyboardKey::Backslash => icon!(keyboard_mouse::KEYBOARD_SLASH_BACK),
            KeyboardKey::CapsLock => icon!(keyboard_mouse::KEYBOARD_CAPSLOCK),
            KeyboardKey::Semicolon => icon!(keyboard_mouse::KEYBOARD_SEMICOLON),
            KeyboardKey::Quote => icon!(keyboard_mouse::KEYBOARD_APOSTROPHE),
            KeyboardKey::Enter => icon!(keyboard_mouse::KEYBOARD_ENTER),
            KeyboardKey::ShiftLeft | KeyboardKey::ShiftRight => {
                icon!(keyboard_mouse::KEYBOARD_SHIFT)
            }
            KeyboardKey::Comma => icon!(keyboard_mouse::KEYBOARD_COMMA),
            KeyboardKey::Period | KeyboardKey::NumpadDecimal => {
                icon!(keyboard_mouse::KEYBOARD_PERIOD)
            }
            KeyboardKey::Slash | KeyboardKey::NumpadDivide => {
                icon!(keyboard_mouse::KEYBOARD_SLASH_FORWARD)
            }
            KeyboardKey::ControlLeft | KeyboardKey::ControlRight => {
                icon!(keyboard_mouse::KEYBOARD_CTRL)
            }
            KeyboardKey::MetaLeft | KeyboardKey::MetaRight => {
                icon!(keyboard_mouse::KEYBOARD_WIN)
            }
            KeyboardKey::AltLeft | KeyboardKey::AltRight => {
                icon!(keyboard_mouse::KEYBOARD_ALT)
            }
            KeyboardKey::Space => icon!(keyboard_mouse::KEYBOARD_SPACE),
            KeyboardKey::Insert => icon!(keyboard_mouse::KEYBOARD_INSERT),
            KeyboardKey::Delete => icon!(keyboard_mouse::KEYBOARD_DELETE),
            KeyboardKey::Home => icon!(keyboard_mouse::KEYBOARD_HOME),
            KeyboardKey::End => icon!(keyboard_mouse::KEYBOARD_END),
            KeyboardKey::PageUp => icon!(keyboard_mouse::KEYBOARD_PAGE_UP),
            KeyboardKey::PageDown => icon!(keyboard_mouse::KEYBOARD_PAGE_DOWN),
            KeyboardKey::ArrowUp => icon!(keyboard_mouse::KEYBOARD_ARROW_UP),
            KeyboardKey::ArrowDown => icon!(keyboard_mouse::KEYBOARD_ARROW_DOWN),
            KeyboardKey::ArrowLeft => icon!(keyboard_mouse::KEYBOARD_ARROW_LEFT),
            KeyboardKey::ArrowRight => icon!(keyboard_mouse::KEYBOARD_ARROW_RIGHT),
            KeyboardKey::NumLock => icon!(keyboard_mouse::KEYBOARD_NUMLOCK),
            KeyboardKey::NumpadMultiply => icon!(keyboard_mouse::KEYBOARD_ASTERISK),
            KeyboardKey::NumpadAdd => icon!(keyboard_mouse::KEYBOARD_NUMPAD_PLUS),
            KeyboardKey::NumpadEnter => icon!(keyboard_mouse::KEYBOARD_NUMPAD_ENTER),
            _ => icon!(keyboard_mouse::KEYBOARD),
        },
        Target::Mouse { mouse } => match mouse {
            MouseAction::Left => icon!(keyboard_mouse::MOUSE_LEFT),
            MouseAction::Right => icon!(keyboard_mouse::MOUSE_RIGHT),
            MouseAction::Middle => icon!(keyboard_mouse::MOUSE_SCROLL),
            MouseAction::X1 => icon!(keyboard_mouse::MOUSE_SIDE_BACK),
            MouseAction::X2 => icon!(keyboard_mouse::MOUSE_SIDE_FORWARD),
            MouseAction::WheelUp => icon!(keyboard_mouse::MOUSE_SCROLL_UP),
            MouseAction::WheelDown => icon!(keyboard_mouse::MOUSE_SCROLL_DOWN),
            MouseAction::WheelLeft | MouseAction::WheelRight => {
                icon!(keyboard_mouse::MOUSE_HORIZONTAL)
            }
        },
        Target::Plugin { .. } => icon!(navigation::PLUGIN),
        Target::System { system } => match system {
            SystemButton::Shift0 => icon!(system::SHIFT0),
            SystemButton::Shift1 => icon!(system::SHIFT1),
            SystemButton::Shift2 => icon!(system::SHIFT2),
            SystemButton::Shift3 => icon!(system::SHIFT3),
        },
    }
}

pub(in crate::ui) fn button_icon(
    button: GamepadButton,
    device: &crate::mapping::gamepad::device::models::DeviceDefinition,
) -> svg::Handle {
    builtin_icon(button.into(), device)
}
