//! 映射控件名称、图标系列与输出设备回退规则。

use padnorm_core::mapping::GamepadButton;
use padnorm_core::mapping::TouchpadAction;
use padnorm_core::mapping::gamepad::models;
use padnorm_core::settings::profile::Profile;

use super::*;
use crate::assets::keys::button_model;
use crate::ui::app::theme::Palette;

#[test]
fn common_button_names_and_family_keycaps() {
    use GamepadButton::*;
    use OutputKind::*;
    use padnorm_i18n::message::*;

    for (model, south, guide) in [
        (DualSenseEdge, gamepad_button_cross(), gamepad_button_ps()),
        (Xbox360, gamepad_button_a(), gamepad_button_xbox()),
        (
            NintendoSwitch2Pro,
            gamepad_button_b(),
            gamepad_button_home(),
        ),
    ] {
        assert_eq!(
            button_label(LeftShoulder, model.model()),
            gamepad_left_shoulder()
        );
        assert_eq!(
            button_label(LeftTrigger, model.model()),
            gamepad_left_trigger()
        );
        assert_eq!(button_label(South, model.model()), south);
        assert_eq!(button_label(Guide, model.model()), guide);
    }
    assert_eq!(
        button_label(RightPaddle2, DualSenseEdge.model()),
        gamepad_right_fn()
    );
    assert_eq!(
        button_label(RightPaddle2, Xbox360.model()),
        gamepad_right_paddle2()
    );
}

#[test]
fn edge_to_ds4_keeps_only_unavailable_targets_in_the_input_model() {
    use GamepadButton::*;
    use OutputKind::*;
    use iced_controls::graphics::Icon;

    let device = &models::DUALSENSE_EDGE;
    let palette = Palette::default();
    let icons = Default::default();
    for &button in device.input_buttons {
        let expected = match button {
            Misc1 | LeftPaddle1 | RightPaddle1 | LeftPaddle2 | RightPaddle2 => DualSenseEdge,
            _ => DualShock4,
        };
        assert_eq!(
            button_model(button, Some(DualShock4), device),
            expected.model()
        );
        let Icon::Svg(icon) = target_icon(
            palette.mapping_icon_foreground,
            &button.into(),
            Some(DualShock4),
            device,
            &icons,
        ) else {
            panic!("手柄目标使用内置 SVG 图标");
        };
        assert_eq!(
            icon.id(),
            Selection::Button(button)
                .icon(palette.mapping_icon_foreground, expected.model())
                .id(),
            "{button:?}"
        );
    }
}

#[test]
fn mapped_button_icons_follow_output_and_keep_unavailable_buttons() {
    use GamepadButton::*;
    use OutputKind::*;
    use iced_controls::graphics::Icon;
    use padnorm_core::mapping::TouchpadSide;

    use crate::assets::navigation;

    macro_rules! asset {
        ($path:literal) => {
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/src/ui/assets/keys/",
                $path,
                ".svg"
            ))
        };
    }

    let palette = Palette::default();
    let icons = Default::default();
    let foreground = palette.mapping_icon_foreground;
    let expected_id = |svg| recolor_icon(svg, foreground).id();
    let mapped_id = |button: GamepadButton, output, device| {
        let Icon::Svg(icon) = target_icon(foreground, &button.into(), output, device, &icons)
        else {
            panic!("手柄目标使用内置 SVG 图标");
        };
        icon.id()
    };
    for (button, output, expected) in [
        (
            South,
            DualSenseEdge,
            asset!("PlayStation Series/Vector/playstation_button_cross"),
        ),
        (South, Xbox360, asset!("Xbox Series/Vector/xbox_button_a")),
        (
            South,
            NintendoSwitch2Pro,
            asset!("Nintendo Switch 2/Vector/switch_button_b"),
        ),
        (
            East,
            NintendoSwitch2Pro,
            asset!("Nintendo Switch 2/Vector/switch_button_a"),
        ),
        (
            West,
            NintendoSwitch2Pro,
            asset!("Nintendo Switch 2/Vector/switch_button_y"),
        ),
        (
            North,
            NintendoSwitch2Pro,
            asset!("Nintendo Switch 2/Vector/switch_button_x"),
        ),
        (
            LeftTrigger,
            NintendoSwitch2Pro,
            asset!("Nintendo Switch 2/Vector/switch_button_zl"),
        ),
        (
            LeftStick,
            NintendoSwitch2Pro,
            asset!("Nintendo Switch 2/Vector/switch_stick_side_l"),
        ),
        (
            RightStick,
            NintendoSwitch2Pro,
            asset!("Nintendo Switch 2/Vector/switch_stick_side_r"),
        ),
        (
            Guide,
            NintendoSwitch2Pro,
            asset!("Nintendo Switch 2/Vector/switch_button_home"),
        ),
        (
            Misc1,
            NintendoSwitch2Pro,
            asset!("Nintendo Switch 2/Vector/switch_button_sync"),
        ),
        (
            Misc2,
            NintendoSwitch2Pro,
            asset!("Nintendo Switch 2/Vector/switch_button_c"),
        ),
        (
            LeftPaddle1,
            NintendoSwitch2Pro,
            asset!("Nintendo Switch 2/Vector/switch_button_gl"),
        ),
        (
            RightPaddle1,
            NintendoSwitch2Pro,
            asset!("Nintendo Switch 2/Vector/switch_button_gr"),
        ),
        (
            Misc1,
            DualSense,
            asset!("PlayStation Series/Vector/playstation5_button_mute"),
        ),
        (Misc2, DualSense, navigation::GAMEPAD),
        (Misc2, Xbox360, navigation::GAMEPAD),
        (
            South,
            DualShock4,
            asset!("PlayStation Series/Vector/playstation_button_cross"),
        ),
        (
            Back,
            DualShock4,
            asset!("PlayStation Series/Vector/playstation4_button_share"),
        ),
        (
            Start,
            DualShock4,
            asset!("PlayStation Series/Vector/playstation4_button_options"),
        ),
        (
            Touchpad,
            DualShock4,
            asset!("PlayStation Series/Vector/playstation4_touchpad_press"),
        ),
        (Touchpad, Xbox360, navigation::GAMEPAD),
        (
            LeftPaddle1,
            Xbox360,
            asset!("Xbox Series/Vector/xbox_elite_paddle_top_left"),
        ),
        (
            RightPaddle1,
            Xbox360,
            asset!("Xbox Series/Vector/xbox_elite_paddle_top_right"),
        ),
        (
            LeftPaddle2,
            Xbox360,
            asset!("Xbox Series/Vector/xbox_elite_paddle_bottom_left"),
        ),
        (
            RightPaddle2,
            Xbox360,
            asset!("Xbox Series/Vector/xbox_elite_paddle_bottom_right"),
        ),
        (
            LeftPaddle1,
            DualSenseEdge,
            asset!("PlayStation Series/Vector/playstation5_elite_lb"),
        ),
        (
            RightPaddle2,
            DualSenseEdge,
            asset!("PlayStation Series/Vector/playstation5_elite_fn_r"),
        ),
    ] {
        assert_eq!(
            mapped_id(button, Some(output), &models::STANDARD_GAMEPAD),
            expected_id(expected),
            "{output:?} {button:?}"
        );
    }
    let steam = &models::STEAM_CONTROLLER;
    let xbox = Some(Xbox360);
    for (button, native) in [
        (South, asset!("Steam Controller/Vector/steamdeck_button_a")),
        (East, asset!("Steam Controller/Vector/steamdeck_button_b")),
        (West, asset!("Steam Controller/Vector/steamdeck_button_x")),
        (North, asset!("Steam Controller/Vector/steamdeck_button_y")),
        (
            Guide,
            asset!("Steam Controller/Vector/steamdeck_button_guide"),
        ),
        (
            LeftStick,
            asset!("Steam Controller/Vector/steamdeck_stick_side_l"),
        ),
    ] {
        assert_eq!(mapped_id(button, None, steam), expected_id(native));
        assert_eq!(
            mapped_id(button, xbox, steam),
            expected_id(visuals(Xbox360.model()).button(button))
        );
    }
    let steam_label = |button, output| button_label(button, button_model(button, output, steam));
    for output in [None, xbox] {
        assert_eq!(
            mapped_id(RightPaddle2, output, steam),
            expected_id(asset!("Steam Controller/Vector/steamdeck_button_r5"))
        );
        assert_eq!(steam_label(RightPaddle2, output), "R5");
    }
    assert_eq!(steam_label(Guide, None), "Steam");
    assert_eq!(
        steam_label(Guide, xbox),
        padnorm_i18n::message::gamepad_button_xbox()
    );
    for (selection, output, expected) in [
        (
            Selection::LeftStick,
            NintendoSwitch2Pro,
            asset!("Nintendo Switch 2/Vector/switch_stick_top_l"),
        ),
        (
            Selection::RightStick,
            NintendoSwitch2Pro,
            asset!("Nintendo Switch 2/Vector/switch_stick_top_r"),
        ),
        (
            Selection::Touchpad(
                padnorm_core::mapping::TouchpadId::First.region(TouchpadSide::Left),
            ),
            DualShock4,
            asset!("PlayStation Series/Vector/playstation4_touchpad_press_left"),
        ),
        (
            Selection::Touchpad(
                padnorm_core::mapping::TouchpadId::First.region(TouchpadSide::Right),
            ),
            DualShock4,
            asset!("PlayStation Series/Vector/playstation4_touchpad_press_right"),
        ),
        (
            Selection::Touchpad(
                padnorm_core::mapping::TouchpadId::First.region(TouchpadSide::Whole),
            ),
            DualSense,
            asset!("PlayStation Series/Vector/playstation5_touchpad_press"),
        ),
    ] {
        assert_eq!(
            selection
                .icon(palette.mapping_icon_foreground, output.model())
                .id(),
            expected_id(expected),
            "{output:?} {selection:?}"
        );
    }
}

#[test]
fn default_and_explicit_output_keep_distinct_button_models() {
    for &device in models::DEVICES {
        for &button in device.input_buttons {
            assert_eq!(button_model(button, None, device), device);
        }
        let kind = device.default_output;
        for &button in kind.output_buttons() {
            assert_eq!(button_model(button, Some(kind), device), kind.model());
        }
    }
}

#[test]
fn touchpad_icon_prefers_remapped_touch_then_press_then_the_physical_region() {
    use GamepadButton::*;
    use padnorm_core::mapping::ButtonBinding;
    use padnorm_core::mapping::TouchpadId;
    use padnorm_core::mapping::TouchpadSide;
    use padnorm_core::mapping::gamepad::models::TouchpadCapability;

    let device = &models::STEAM_CONTROLLER;
    let capabilities = device.input_capabilities();
    let region = TouchpadId::Second.region(TouchpadSide::Left);
    let selection = Selection::Touchpad(region);
    let foreground = Palette::default().mapping_icon_foreground;
    let icons = PluginButtonIcons::default();
    let output = OutputKind::Xbox360;
    let mut draft = Profile {
        output: Some(output),
        ..Profile::default()
    };
    let native = selection.icon(foreground, device).id();
    let button = |key| Selection::Button(key).icon(foreground, output.model()).id();
    let touch_only = InputCapabilities::new(
        [],
        [],
        &[TouchpadCapability {
            fingers: 1,
            press: None,
        }; 2],
    );
    for (capabilities, touch, press, expected) in [
        (capabilities, None, None, native),
        (capabilities, None, Some(Touchpad), native),
        (capabilities, None, Some(South), button(South)),
        (capabilities, Some(East), None, button(East)),
        (capabilities, Some(East), Some(South), button(East)),
        (capabilities, Some(Touchpad), Some(South), button(South)),
        (touch_only, None, Some(South), native),
    ] {
        let layer = &mut draft.layers[0];
        layer.set_touchpad_binding(
            region,
            TouchpadAction::Touch,
            touch.map(ButtonBinding::identity),
        );
        layer.set_touchpad_binding(
            region,
            TouchpadAction::Press,
            press.map(ButtonBinding::identity),
        );
        let editor = Editor {
            device,
            capabilities,
            selection,
            draft: &draft,
            layer: 0,
        };
        let Icon::Svg(icon) = selection.mapped_icon(foreground, &editor, &icons) else {
            panic!("触摸板和手柄目标使用内置 SVG 图标");
        };
        assert_eq!(icon.id(), expected);
    }
}
