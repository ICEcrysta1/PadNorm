//! 映射控件名称、图标系列与输出设备回退规则。

use padnorm_core::mapping::GamepadButton;
use padnorm_core::mapping::gamepad::models;
use padnorm_core::mapping::gamepad::models::OutputKind;

use super::*;
use crate::assets::keys::button_model;
use crate::assets::keys::target_icon;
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

    use crate::assets::keys::button_icon;

    let device = &models::DUALSENSE_EDGE;
    let palette = Palette::default();
    let icons = Default::default();
    for &button in device.input_buttons {
        let expected = match button {
            Misc1 | LeftPaddle1 | RightPaddle1 | LeftPaddle2 | RightPaddle2 => DualSenseEdge,
            _ => DualShock4,
        };
        assert_eq!(button_model(button, DualShock4, device), expected.model());
        let Icon::Svg(icon) = target_icon(
            palette.mapping_icon_foreground,
            &button.into(),
            DualShock4,
            device,
            &icons,
        ) else {
            panic!("手柄目标使用内置 SVG 图标");
        };
        assert_eq!(
            icon.id(),
            button_icon(button, expected.model(), palette.mapping_icon_foreground).id(),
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
    let expected_id = |svg| recolor_icon(svg, palette.mapping_icon_foreground).id();
    for (button, output, expected) in [
        (
            South,
            DualSenseEdge,
            asset!("PlayStation Series/Vector/playstation_button_cross"),
        ),
        (
            South,
            models::STANDARD_GAMEPAD.default_output,
            asset!("Xbox Series/Vector/xbox_button_a"),
        ),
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
        let Icon::Svg(icon) = target_icon(
            palette.mapping_icon_foreground,
            &button.into(),
            output,
            &models::STANDARD_GAMEPAD,
            &icons,
        ) else {
            panic!("手柄目标使用内置 SVG 图标");
        };
        assert_eq!(icon.id(), expected_id(expected), "{output:?} {button:?}");
    }
    for (button, expected) in [
        (South, asset!("Steam Controller/Vector/steamdeck_button_a")),
        (East, asset!("Steam Controller/Vector/steamdeck_button_b")),
        (West, asset!("Steam Controller/Vector/steamdeck_button_x")),
        (North, asset!("Steam Controller/Vector/steamdeck_button_y")),
        (
            Guide,
            asset!("Steam Controller/Vector/steamdeck_button_guide"),
        ),
        (
            RightPaddle2,
            asset!("Steam Controller/Vector/steamdeck_button_r5"),
        ),
    ] {
        let device = &models::STEAM_CONTROLLER;
        assert_eq!(button_model(button, Xbox360, device), device);
        let Icon::Svg(icon) = target_icon(
            palette.mapping_icon_foreground,
            &button.into(),
            Xbox360,
            device,
            &icons,
        ) else {
            panic!()
        };
        assert_eq!(icon.id(), expected_id(expected));
    }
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
