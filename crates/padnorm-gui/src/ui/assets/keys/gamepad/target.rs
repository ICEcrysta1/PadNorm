//! 映射目标共用的图标查找和设备回退规则。

use std::collections::BTreeMap;

use iced_controls::graphics::Icon;
use iced_controls::render::image;
use iced_controls::style::Color;
use padnorm_core::mapping::GamepadButton;
use padnorm_core::mapping::KeyboardKey;
use padnorm_core::mapping::MouseAction;
use padnorm_core::mapping::Target;
use padnorm_core::mapping::gamepad::models::DeviceDefinition;
use padnorm_core::mapping::gamepad::models::OutputKind;
use padnorm_core::plugins::ButtonTarget;

use super::super::keyboard_mouse;
use super::super::system;
use super::icons::button_icon;
use super::icons::recolor_icon;
use crate::assets::navigation;

pub(crate) type PluginButtonIcons = BTreeMap<ButtonTarget, image::Handle>;

/// 切换输出后保留旧绑定。输出没有对应按键时，沿用实体手柄的图标和名称。
pub(crate) fn button_model(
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

pub(crate) fn target_icon(
    foreground: Color,
    target: &Target,
    output: OutputKind,
    device: &DeviceDefinition,
    icons: &PluginButtonIcons,
) -> Icon {
    let mapping_svg = |source| recolor_icon(source, foreground);
    let icon = match target {
        Target::Gamepad { gamepad } => {
            button_icon(*gamepad, button_model(*gamepad, output, device), foreground)
        }
        Target::Keyboard { keyboard } => mapping_svg(keyboard_icon(*keyboard)),
        Target::Mouse { mouse } => mapping_svg(mouse_icon(*mouse)),
        Target::System { system } => mapping_svg(system::SHIFT[system.layer()]),
        Target::Plugin { plugin } => {
            if let Some(icon) = icons.get(plugin) {
                return Icon::Png(icon.clone());
            }
            mapping_svg(navigation::PLUGIN)
        }
    };
    icon.into()
}

fn keyboard_icon(key: KeyboardKey) -> &'static str {
    use KeyboardKey::*;

    match key {
        A => keyboard_mouse::KEYBOARD_A,
        B => keyboard_mouse::KEYBOARD_B,
        C => keyboard_mouse::KEYBOARD_C,
        D => keyboard_mouse::KEYBOARD_D,
        E => keyboard_mouse::KEYBOARD_E,
        F => keyboard_mouse::KEYBOARD_F,
        G => keyboard_mouse::KEYBOARD_G,
        H => keyboard_mouse::KEYBOARD_H,
        I => keyboard_mouse::KEYBOARD_I,
        J => keyboard_mouse::KEYBOARD_J,
        K => keyboard_mouse::KEYBOARD_K,
        L => keyboard_mouse::KEYBOARD_L,
        M => keyboard_mouse::KEYBOARD_M,
        N => keyboard_mouse::KEYBOARD_N,
        O => keyboard_mouse::KEYBOARD_O,
        P => keyboard_mouse::KEYBOARD_P,
        Q => keyboard_mouse::KEYBOARD_Q,
        R => keyboard_mouse::KEYBOARD_R,
        S => keyboard_mouse::KEYBOARD_S,
        T => keyboard_mouse::KEYBOARD_T,
        U => keyboard_mouse::KEYBOARD_U,
        V => keyboard_mouse::KEYBOARD_V,
        W => keyboard_mouse::KEYBOARD_W,
        X => keyboard_mouse::KEYBOARD_X,
        Y => keyboard_mouse::KEYBOARD_Y,
        Z => keyboard_mouse::KEYBOARD_Z,
        Digit0 | Numpad0 => keyboard_mouse::KEYBOARD_0,
        Digit1 | Numpad1 => keyboard_mouse::KEYBOARD_1,
        Digit2 | Numpad2 => keyboard_mouse::KEYBOARD_2,
        Digit3 | Numpad3 => keyboard_mouse::KEYBOARD_3,
        Digit4 | Numpad4 => keyboard_mouse::KEYBOARD_4,
        Digit5 | Numpad5 => keyboard_mouse::KEYBOARD_5,
        Digit6 | Numpad6 => keyboard_mouse::KEYBOARD_6,
        Digit7 | Numpad7 => keyboard_mouse::KEYBOARD_7,
        Digit8 | Numpad8 => keyboard_mouse::KEYBOARD_8,
        Digit9 | Numpad9 => keyboard_mouse::KEYBOARD_9,
        F1 => keyboard_mouse::KEYBOARD_F1,
        F2 => keyboard_mouse::KEYBOARD_F2,
        F3 => keyboard_mouse::KEYBOARD_F3,
        F4 => keyboard_mouse::KEYBOARD_F4,
        F5 => keyboard_mouse::KEYBOARD_F5,
        F6 => keyboard_mouse::KEYBOARD_F6,
        F7 => keyboard_mouse::KEYBOARD_F7,
        F8 => keyboard_mouse::KEYBOARD_F8,
        F9 => keyboard_mouse::KEYBOARD_F9,
        F10 => keyboard_mouse::KEYBOARD_F10,
        F11 => keyboard_mouse::KEYBOARD_F11,
        F12 => keyboard_mouse::KEYBOARD_F12,
        Escape => keyboard_mouse::KEYBOARD_ESCAPE,
        PrintScreen => keyboard_mouse::KEYBOARD_PRINTSCREEN,
        ScrollLock => keyboard_mouse::KEYBOARD_SCROLL_LOCK,
        Pause => keyboard_mouse::KEYBOARD_PAUSE_BREAK,
        Minus | NumpadSubtract => keyboard_mouse::KEYBOARD_MINUS,
        Equal => keyboard_mouse::KEYBOARD_EQUALS,
        Backspace => keyboard_mouse::KEYBOARD_BACKSPACE,
        Tab => keyboard_mouse::KEYBOARD_TAB,
        BracketLeft => keyboard_mouse::KEYBOARD_BRACKET_OPEN,
        BracketRight => keyboard_mouse::KEYBOARD_BRACKET_CLOSE,
        Backslash => keyboard_mouse::KEYBOARD_SLASH_BACK,
        CapsLock => keyboard_mouse::KEYBOARD_CAPSLOCK,
        Semicolon => keyboard_mouse::KEYBOARD_SEMICOLON,
        Quote => keyboard_mouse::KEYBOARD_APOSTROPHE,
        Enter => keyboard_mouse::KEYBOARD_ENTER,
        ShiftLeft | ShiftRight => keyboard_mouse::KEYBOARD_SHIFT,
        Comma => keyboard_mouse::KEYBOARD_COMMA,
        Period | NumpadDecimal => keyboard_mouse::KEYBOARD_PERIOD,
        Slash | NumpadDivide => keyboard_mouse::KEYBOARD_SLASH_FORWARD,
        ControlLeft | ControlRight => keyboard_mouse::KEYBOARD_CTRL,
        MetaLeft | MetaRight => keyboard_mouse::KEYBOARD_WIN,
        AltLeft | AltRight => keyboard_mouse::KEYBOARD_ALT,
        Space => keyboard_mouse::KEYBOARD_SPACE,
        Insert => keyboard_mouse::KEYBOARD_INSERT,
        Delete => keyboard_mouse::KEYBOARD_DELETE,
        Home => keyboard_mouse::KEYBOARD_HOME,
        End => keyboard_mouse::KEYBOARD_END,
        PageUp => keyboard_mouse::KEYBOARD_PAGE_UP,
        PageDown => keyboard_mouse::KEYBOARD_PAGE_DOWN,
        ArrowUp => keyboard_mouse::KEYBOARD_ARROW_UP,
        ArrowDown => keyboard_mouse::KEYBOARD_ARROW_DOWN,
        ArrowLeft => keyboard_mouse::KEYBOARD_ARROW_LEFT,
        ArrowRight => keyboard_mouse::KEYBOARD_ARROW_RIGHT,
        NumLock => keyboard_mouse::KEYBOARD_NUMLOCK,
        NumpadMultiply => keyboard_mouse::KEYBOARD_ASTERISK,
        NumpadAdd => keyboard_mouse::KEYBOARD_NUMPAD_PLUS,
        NumpadEnter => keyboard_mouse::KEYBOARD_NUMPAD_ENTER,
        _ => keyboard_mouse::KEYBOARD,
    }
}

fn mouse_icon(key: MouseAction) -> &'static str {
    use MouseAction::*;

    match key {
        Left => keyboard_mouse::MOUSE_LEFT,
        Right => keyboard_mouse::MOUSE_RIGHT,
        Middle => keyboard_mouse::MOUSE_SCROLL,
        X1 => keyboard_mouse::MOUSE_SIDE_BACK,
        X2 => keyboard_mouse::MOUSE_SIDE_FORWARD,
        WheelUp => keyboard_mouse::MOUSE_SCROLL_UP,
        WheelDown => keyboard_mouse::MOUSE_SCROLL_DOWN,
        WheelLeft | WheelRight => keyboard_mouse::MOUSE_HORIZONTAL,
    }
}
