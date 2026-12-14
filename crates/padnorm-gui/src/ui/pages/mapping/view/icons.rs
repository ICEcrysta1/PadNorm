//! 映射编辑项的名称与图标，复用设备 SVG 和插件声明的 PNG。

use iced_controls::graphics::Icon;
use iced_controls::render::svg_renderer as svg;
use padnorm_core::mapping::GamepadButton;
use padnorm_core::mapping::KeyboardKey;
use padnorm_core::mapping::MouseAction;
use padnorm_core::mapping::SystemButton;
use padnorm_core::mapping::Target;
use padnorm_core::mapping::TouchpadAction;
use padnorm_core::mapping::TouchpadId;
use padnorm_core::mapping::TouchpadRegion;
use padnorm_core::mapping::TouchpadSide;
use padnorm_core::mapping::gamepad::models::DeviceDefinition;
use padnorm_core::mapping::gamepad::models::InputCapabilities;
use padnorm_core::mapping::gamepad::models::OutputKind;
use padnorm_i18n::message;

use super::super::Selection;
use crate::assets::keys::button_icon;
use crate::assets::keys::button_label;
use crate::assets::keys::keyboard_mouse;
use crate::assets::keys::recolor_icon;
use crate::assets::keys::system;
use crate::assets::keys::visuals;
use crate::assets::navigation;
use crate::ui::theme::Palette;

pub(super) fn touchpad_label(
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

pub(in crate::ui::pages) fn touchpad_action_label(action: TouchpadAction) -> &'static str {
    match action {
        TouchpadAction::Touch => message::mapping_touch(),
        TouchpadAction::Press => message::mapping_press(),
    }
}

impl Selection {
    pub(in crate::ui::pages) fn label(
        self,
        device: &DeviceDefinition,
        capabilities: InputCapabilities,
    ) -> &'static str {
        match self {
            Self::Button(button) => button_label(button, device),
            Self::Touchpad(region) => touchpad_label(region, capabilities),
            Self::LeftStick => message::gamepad_left_stick(),
            Self::RightStick => message::gamepad_right_stick(),
        }
    }

    pub(in crate::ui::pages) fn icon(
        self,
        palette: Palette,
        device: &DeviceDefinition,
    ) -> svg::Handle {
        let icons = visuals(device);
        let source = match self {
            Self::Button(button) => icons.button(button),
            Self::Touchpad(region) => icons.touchpad(region),
            Self::LeftStick => icons.left_stick,
            Self::RightStick => icons.right_stick,
        };
        recolor_icon(source, palette.mapping_icon_foreground)
    }
}

/// 切换输出后保留旧绑定。输出没有对应按键时，沿用实体手柄的图标和名称。
pub(super) fn button_model(
    button: GamepadButton,
    output: OutputKind,
    device: &DeviceDefinition,
) -> &DeviceDefinition {
    if output.supports_button(button) && output != device.default_output {
        output.model()
    } else {
        device
    }
}

pub(super) fn target_icon(
    palette: Palette,
    target: &Target,
    output: OutputKind,
    device: &DeviceDefinition,
    icons: &crate::ui::pages::plugin::ButtonIcons,
) -> Icon {
    let mapping_svg = |source| recolor_icon(source, palette.mapping_icon_foreground);
    let icon = match target {
        Target::Gamepad { gamepad } => button_icon(
            *gamepad,
            button_model(*gamepad, output, device),
            palette.mapping_icon_foreground,
        ),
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
        Target::Plugin { plugin } => {
            if let Some(icon) = icons.get(plugin) {
                return Icon::Png(icon.clone());
            }
            mapping_svg(navigation::PLUGIN)
        }
        Target::System { system } => match system {
            SystemButton::Shift0 => mapping_svg(system::SHIFT0),
            SystemButton::Shift1 => mapping_svg(system::SHIFT1),
            SystemButton::Shift2 => mapping_svg(system::SHIFT2),
            SystemButton::Shift3 => mapping_svg(system::SHIFT3),
        },
    };
    icon.into()
}
