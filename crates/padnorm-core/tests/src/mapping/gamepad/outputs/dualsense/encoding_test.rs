//! DualSense映射行为回归，覆盖结构化输出、输入边沿与跨设备映射。

use std::time::Duration;

use padnorm_gamepad::inputs::Sample;
use padnorm_viiper::test_support::Contact;
use padnorm_viiper::test_support::DeviceState;
use padnorm_viiper::test_support::from_mapped;

use crate::mapping::ButtonBinding;
use crate::mapping::GamepadButton;
use crate::mapping::Mapper;
use crate::mapping::Target;
use crate::mapping::gamepad::PressTable;
use crate::mapping::gamepad::controls::touchpad::TouchpadConfig;
use crate::mapping::gamepad::controls::touchpad::TouchpadRegionConfig;
use crate::mapping::gamepad::outputs::tests::DualSenseReport as DualSenseInputReport;
use crate::mapping::gamepad::outputs::tests::dualsense_input;
use crate::mapping::gamepad::outputs::tests::encode_dualsense as encode;
use crate::mapping::keyboard::Key as KeyboardKey;
use crate::mapping::keyboard::State as KeyboardState;
use crate::mapping::mouse::Action as MouseAction;
use crate::mapping::mouse::State as MouseState;
use crate::settings::profile::Layer;
use crate::settings::profile::Profile;

fn edge_model() -> &'static padnorm_gamepad::models::DeviceDefinition {
    padnorm_gamepad::models::find("dualsense_edge").unwrap()
}

struct ButtonFixture(Mapper, padnorm_gamepad::inputs::Touchpad);

impl ButtonFixture {
    fn new(bindings: PressTable<ButtonBinding>, touchpad: &TouchpadConfig) -> Self {
        Self(
            Mapper::new(
                Self::profile(bindings, touchpad),
                edge_model().input_capabilities(),
                Default::default(),
            ),
            Default::default(),
        )
    }

    fn profile(bindings: PressTable<ButtonBinding>, touchpad: &TouchpadConfig) -> Profile {
        let mut layer = Layer::for_device(edge_model());
        for (&button, binding) in &mut layer.buttons {
            binding.clone_from(&bindings[button.into()]);
        }
        layer.touchpad = Some(touchpad.clone());
        Profile {
            touchpad_split: Some(true),
            ..layered(layer)
        }
    }

    fn replace(&mut self, bindings: PressTable<ButtonBinding>, touchpad: &TouchpadConfig) {
        self.0.replace(Self::profile(bindings, touchpad));
    }

    fn process(
        &mut self,
        input: &DualSenseInputReport,
        values: [u8; 2],
        pressed: [bool; 2],
        now: Duration,
    ) -> (DualSenseInputReport, KeyboardState, MouseState) {
        let controls = edge_model().input_buttons;
        let mut frame = dualsense_input(input, controls, &mut self.1);
        for (index, button) in [GamepadButton::LeftTrigger, GamepadButton::RightTrigger]
            .into_iter()
            .enumerate()
        {
            frame.raw.set_control(
                button,
                padnorm_plugin_api::ButtonState {
                    value: values[index],
                    pressed: pressed[index],
                },
            );
        }
        let output = self.0.apply_test_at(frame, now, &[]);
        (
            encode(input, controls, &output),
            self.0.keyboard_state(),
            self.0.mouse_state(),
        )
    }
}

fn layered(layer: Layer) -> Profile {
    Profile {
        layers: std::array::from_fn(|_| layer.clone()),
        ..Profile::for_device(edge_model())
    }
}

fn apply_layered(mapper: &mut Mapper, input: &DualSenseInputReport) -> DualSenseInputReport {
    apply(mapper, input, edge_model().input_buttons)
}

fn apply(
    mapper: &mut Mapper,
    input: &DualSenseInputReport,
    controls: &[GamepadButton],
) -> DualSenseInputReport {
    encode(
        input,
        controls,
        &mapper.apply(
            dualsense_input(input, controls, &mut Default::default()),
            &[],
        ),
    )
}

impl Layer {
    fn parse_for_device(
        content: &str,
        device: &padnorm_gamepad::models::DeviceDefinition,
    ) -> std::io::Result<Self> {
        let layer: Self = serde_saphyr::from_str(content).map_err(std::io::Error::other)?;
        layered(layer.clone()).validate_for_device(device)?;
        Ok(layer)
    }

    fn to_yaml(&self) -> std::io::Result<String> {
        serde_saphyr::to_string(self).map_err(std::io::Error::other)
    }
}

fn identity() -> PressTable<ButtonBinding> {
    PressTable::from_fn(|source| ButtonBinding::identity(source.output_button()))
}

fn default_engine(bindings: PressTable<ButtonBinding>) -> ButtonFixture {
    ButtonFixture::new(bindings, &TouchpadConfig::default())
}

fn report() -> DualSenseInputReport {
    let mut bytes = std::array::from_fn(|i| (i * 3) as u8);
    bytes[0] = 1;
    bytes[5..=6].fill(0);
    bytes[8] = 8;
    bytes[9] = 0;
    bytes[10] = 8;
    DualSenseInputReport::from_bytes(bytes).unwrap()
}

fn process(
    engine: &mut ButtonFixture,
    input: &DualSenseInputReport,
    millis: u64,
) -> DualSenseInputReport {
    engine
        .process(
            input,
            [input.as_bytes()[5], input.as_bytes()[6]],
            [
                input.pressed(GamepadButton::LeftTrigger),
                input.pressed(GamepadButton::RightTrigger),
            ],
            Duration::from_millis(millis),
        )
        .0
}

fn set_contacts(input: &mut DualSenseInputReport, positions: [Option<u16>; 2]) {
    let bytes = input.as_bytes_mut();
    for (index, x) in positions.into_iter().enumerate() {
        let offset = 33 + index * 4;
        bytes[offset..offset + 4].fill(0);
        bytes[offset] = index as u8 | if x.is_none() { 0x80 } else { 0 };
        if let Some(x) = x {
            bytes[offset + 1] = x as u8;
            bytes[offset + 2] = (x >> 8) as u8;
        }
    }
}

#[test]
fn keyboard_targets_reuse_turbo_toggle_and_consume_mapped_touch_contacts() {
    let target = Target::Keyboard {
        keyboard: KeyboardKey::N,
    };
    let mut bindings = identity();
    let binding = &mut bindings[GamepadButton::South.into()];
    binding.target = target.clone();
    binding.toggle = true;
    binding.turbo = true;
    let mut engine = default_engine(bindings);
    let mut input = report();
    for (time, down, expected) in [
        (0, true, true),
        (49, true, true),
        (50, true, false),
        (100, true, true),
        (110, false, true),
        (150, false, false),
        (200, true, false),
    ] {
        input.set_button(GamepadButton::South, down);
        let (output, keyboard, _) =
            engine.process(&input, [0; 2], [false; 2], Duration::from_millis(time));
        assert_eq!(keyboard.pressed(KeyboardKey::N), expected, "{time}ms");
        let mut preserved = input;
        preserved.set_button(GamepadButton::South, false);
        assert_eq!(output, preserved);
    }

    let mut touchpad = TouchpadConfig::default();
    touchpad.left.touch = Some(ButtonBinding {
        target,
        ..ButtonBinding::identity(GamepadButton::TouchpadClick)
    });
    let mut engine = ButtonFixture::new(identity(), &touchpad);
    let mut input = report();
    set_contacts(&mut input, [Some(100), None]);
    let (output, keyboard, _) = engine.process(&input, [0; 2], [false; 2], Duration::ZERO);
    assert!(keyboard.pressed(KeyboardKey::N));
    let mut preserved = input;
    preserved.as_bytes_mut()[33] |= 0x80;
    assert_eq!(output, preserved);
    set_contacts(&mut input, [None, None]);
    assert!(
        !engine
            .process(&input, [0; 2], [false; 2], Duration::from_millis(1))
            .1
            .pressed(KeyboardKey::N)
    );
}

#[test]
fn touchpad_regions_switch_between_touch_and_press_and_retain_press_location() {
    let touchpad = TouchpadConfig {
        left: TouchpadRegionConfig {
            touch: Some(ButtonBinding::identity(GamepadButton::South)),
            press: Some(ButtonBinding::identity(GamepadButton::East)),
        },
        right: TouchpadRegionConfig {
            touch: Some(ButtonBinding::identity(GamepadButton::West)),
            press: Some(ButtonBinding::identity(GamepadButton::North)),
        },
        ..TouchpadConfig::default()
    };
    let mut engine = ButtonFixture::new(identity(), &touchpad);
    let mut input = report();
    for (positions, press, expected) in [
        ([Some(959), None], false, 0x28),
        ([Some(959), None], true, 0x48),
        ([None, None], true, 0x48),
        ([Some(959), None], false, 0x28),
        ([Some(960), None], false, 0x18),
        ([Some(960), None], true, 0x88),
        ([Some(200), Some(1500)], true, 0xc8),
        ([Some(200), Some(1500)], false, 0x38),
        ([None, None], false, 8),
    ] {
        set_contacts(&mut input, positions);
        input.set_button(GamepadButton::TouchpadClick, press);
        let output = process(&mut engine, &input, 0);
        assert_eq!(output.as_bytes()[8], expected);
        assert!(!output.pressed(GamepadButton::TouchpadClick));
        let mut preserved = input;
        if !press {
            preserved.as_bytes_mut()[33] |= 0x80;
            preserved.as_bytes_mut()[37] |= 0x80;
        }
        assert_eq!(&output.as_bytes()[11..], &preserved.as_bytes()[11..]);
    }

    // 从未收到有效触点时没有左右依据，保留普通按压，不能随机触发某一侧。
    let mut engine = ButtonFixture::new(identity(), &touchpad);
    input.set_button(GamepadButton::TouchpadClick, true);
    let output = process(&mut engine, &input, 0);
    assert_eq!(output, input);
}

#[test]
fn touchpad_sources_share_targets_and_reload_does_not_latch_a_held_contact() {
    let mut input = report();
    set_contacts(&mut input, [Some(100), Some(1200)]);
    let mut touchpad = TouchpadConfig::default();
    touchpad.left.touch = Some(ButtonBinding::identity(GamepadButton::South));
    touchpad.right.touch = Some(ButtonBinding::identity(GamepadButton::South));
    let mut engine = ButtonFixture::new(identity(), &touchpad);
    assert!(process(&mut engine, &input, 0).pressed(GamepadButton::South));
    set_contacts(&mut input, [None, Some(1200)]);
    assert!(process(&mut engine, &input, 1).pressed(GamepadButton::South));
    set_contacts(&mut input, [None, None]);
    assert!(!process(&mut engine, &input, 2).pressed(GamepadButton::South));

    // 默认直通也要记录区域状态，热加载启用切换模式不能制造一次新的接触沿。
    let mut engine = default_engine(identity());
    set_contacts(&mut input, [Some(100), None]);
    process(&mut engine, &input, 3);
    touchpad.left.touch.as_mut().unwrap().toggle = true;
    engine.replace(identity(), &touchpad);
    assert!(!process(&mut engine, &input, 4).pressed(GamepadButton::South));
    set_contacts(&mut input, [None, None]);
    process(&mut engine, &input, 5);
    set_contacts(&mut input, [Some(100), None]);
    assert!(process(&mut engine, &input, 6).pressed(GamepadButton::South));
    engine.replace(identity(), &touchpad);
    assert!(!process(&mut engine, &input, 7).pressed(GamepadButton::South));
}

#[test]
fn mapped_touch_consumes_only_its_contact_and_press_keeps_both_original_contacts() {
    let mut touchpad = TouchpadConfig::default();
    touchpad.left.touch = Some(ButtonBinding::identity(GamepadButton::South));
    let mut engine = ButtonFixture::new(identity(), &touchpad);
    for (positions, consumed_slot) in [([Some(100), Some(1200)], 0), ([Some(1200), Some(100)], 1)] {
        let mut input = report();
        set_contacts(&mut input, positions);
        input.as_bytes_mut()[33] = 37;
        input.as_bytes_mut()[37] = 75;
        input.as_bytes_mut()[35] |= 0xa0;
        input.as_bytes_mut()[36] = 0x13;
        input.as_bytes_mut()[39] |= 0xb0;
        input.as_bytes_mut()[40] = 0x24;
        let mut expected = input;
        expected.set_button(GamepadButton::South, true);
        expected.as_bytes_mut()[33 + consumed_slot * 4] |= 0x80;
        assert_eq!(process(&mut engine, &input, 0), expected);
        // 后续报告仍从原始触点判断持续接触，不读取已消费输出而误释放。
        assert_eq!(process(&mut engine, &input, 1), expected);

        input.set_button(GamepadButton::TouchpadClick, true);
        assert_eq!(process(&mut engine, &input, 2), input);
        input.set_button(GamepadButton::TouchpadClick, false);
        assert_eq!(process(&mut engine, &input, 3), expected);
    }
}

#[test]
fn unmapped_touchpad_press_keeps_native_output_and_merges_with_a_mapped_side() {
    let mut touchpad = TouchpadConfig::default();
    let mut engine = ButtonFixture::new(identity(), &touchpad);
    let mut input = report();
    for positions in [
        [Some(100), None],
        [None, Some(1200)],
        [Some(100), Some(1200)],
        [None, None],
    ] {
        set_contacts(&mut input, positions);
        input.set_button(GamepadButton::TouchpadClick, true);
        assert_eq!(process(&mut engine, &input, 0), input);
    }

    touchpad.left.press = Some(ButtonBinding::identity(GamepadButton::South));
    let mut engine = ButtonFixture::new(identity(), &touchpad);
    for (positions, cross, native) in [
        ([Some(100), None], true, false),
        ([None, Some(1200)], false, true),
        ([Some(100), Some(1200)], true, true),
    ] {
        set_contacts(&mut input, positions);
        let output = process(&mut engine, &input, 0);
        assert_eq!(output.pressed(GamepadButton::South), cross);
        assert_eq!(output.pressed(GamepadButton::TouchpadClick), native);
        assert_eq!(&output.as_bytes()[11..], &input.as_bytes()[11..]);
    }
}

#[test]
fn whole_touchpad_maps_both_sides_and_switches_without_changing_bindings() {
    use padnorm_gamepad::models::InputCapabilities;

    use crate::mapping::gamepad::Axis;

    let device = edge_model();
    let mut profile = Profile::for_device(device);
    assert!(!profile.touchpad_split());
    let touchpad = profile.layers[0].touchpad_mut().unwrap();
    touchpad.whole.touch = Some(ButtonBinding::identity(GamepadButton::South));
    touchpad.whole.press = Some(ButtonBinding::identity(GamepadButton::East));
    touchpad.left.touch = Some(ButtonBinding::identity(GamepadButton::West));
    let mut mapper = Mapper::new(
        profile.clone(),
        device.input_capabilities(),
        Default::default(),
    );
    let mut input = report();

    for positions in [
        [Some(200), None],
        [None, Some(1500)],
        [Some(200), Some(1500)],
    ] {
        set_contacts(&mut input, positions);
        let output = apply_layered(&mut mapper, &input);
        let mut expected = input;
        expected.as_bytes_mut()[33] |= 0x80;
        expected.as_bytes_mut()[37] |= 0x80;
        expected.set_button(GamepadButton::South, true);
        assert_eq!(output, expected);
    }

    let mut input = report();
    set_contacts(&mut input, [None, None]);
    input.set_button(GamepadButton::TouchpadClick, true);
    let mut expected = input;
    expected.set_button(GamepadButton::TouchpadClick, false);
    expected.set_button(GamepadButton::East, true);
    assert_eq!(apply_layered(&mut mapper, &input), expected);

    mapper.set_input_capabilities(InputCapabilities::new(
        device.input_buttons.iter().copied(),
        Axis::ALL,
        false,
    ));
    assert_eq!(apply_layered(&mut mapper, &input), input);
    mapper.set_input_capabilities(device.input_capabilities());

    #[cfg(padnorm_desktop)]
    {
        profile.touchpad_split = Some(true);
        mapper.replace_if_changed(profile.clone());
        input.set_button(GamepadButton::TouchpadClick, false);
        set_contacts(&mut input, [Some(200), Some(1500)]);
        assert!(apply_layered(&mut mapper, &input).pressed(GamepadButton::West));
        profile.touchpad_split = Some(false);
        mapper.replace_if_changed(profile);
        assert!(apply_layered(&mut mapper, &input).pressed(GamepadButton::South));
    }
}

#[test]
fn every_button_can_be_source_and_target_without_modifying_other_fields() {
    let encodings = [
        (GamepadButton::South, 8, 0x20),
        (GamepadButton::East, 8, 0x40),
        (GamepadButton::West, 8, 0x10),
        (GamepadButton::North, 8, 0x80),
        (GamepadButton::LeftShoulder, 9, 1),
        (GamepadButton::RightShoulder, 9, 2),
        (GamepadButton::LeftTrigger, 9, 4),
        (GamepadButton::RightTrigger, 9, 8),
        (GamepadButton::LeftStick, 9, 0x40),
        (GamepadButton::RightStick, 9, 0x80),
        (GamepadButton::Select, 9, 0x10),
        (GamepadButton::Start, 9, 0x20),
        (GamepadButton::Home, 10, 1),
        (GamepadButton::Microphone, 10, 4),
        (GamepadButton::TouchpadClick, 10, 2),
        (GamepadButton::LeftFunction, 10, 0x10),
        (GamepadButton::RightFunction, 10, 0x20),
        (GamepadButton::LeftPaddle, 10, 0x40),
        (GamepadButton::RightPaddle, 10, 0x80),
    ];
    for (button, byte, mask) in encodings {
        let mut input = report();
        input.as_bytes_mut()[byte] |= mask;
        let mut bindings = identity();
        bindings[button.into()].target = GamepadButton::South.into();
        let mut touchpad = TouchpadConfig::default();
        if button == GamepadButton::TouchpadClick {
            touchpad.left.press = Some(bindings[button.into()].clone());
            touchpad.right.press = Some(bindings[button.into()].clone());
            bindings[button.into()] = ButtonBinding::identity(button);
        }
        let output = process(&mut ButtonFixture::new(bindings, &touchpad), &input, 0);
        assert!(output.pressed(GamepadButton::South), "source {button:?}");
        if button != GamepadButton::South {
            assert!(!output.pressed(button));
        }
        assert_eq!(&output.as_bytes()[11..], &input.as_bytes()[11..]);
        assert_eq!(output.as_bytes()[10] & 8, input.as_bytes()[10] & 8);

        let mut input = report();
        input.as_bytes_mut()[8] |= 0x20;
        let mut bindings = identity();
        bindings[GamepadButton::South.into()].target = button.into();
        let output = process(&mut default_engine(bindings), &input, 0);
        assert_ne!(output.as_bytes()[byte] & mask, 0, "target {button:?}");
    }
    for (button, hat) in [
        (GamepadButton::DpadUp, 0),
        (GamepadButton::DpadRight, 2),
        (GamepadButton::DpadDown, 4),
        (GamepadButton::DpadLeft, 6),
    ] {
        let mut input = report();
        input.as_bytes_mut()[8] = hat;
        let mut bindings = identity();
        bindings[button.into()].target = GamepadButton::South.into();
        let output = process(&mut default_engine(bindings), &input, 0);
        assert_eq!(output.as_bytes()[8], 0x28);
        input.as_bytes_mut()[8] = 0x28;
        let mut bindings = identity();
        bindings[GamepadButton::South.into()].target = button.into();
        let output = process(&mut default_engine(bindings), &input, 0);
        assert_eq!(output.as_bytes()[8], hat);
    }
}

#[test]
fn swap_is_not_cascaded_and_many_to_one_keeps_other_sources_pressed() {
    let mut bindings = identity();
    bindings[GamepadButton::South.into()].target = GamepadButton::East.into();
    bindings[GamepadButton::East.into()].target = GamepadButton::South.into();
    let mut input = report();
    input.as_bytes_mut()[8] = 0x28;
    assert_eq!(
        process(&mut default_engine(bindings.clone()), &input, 0).as_bytes()[8],
        0x48
    );

    bindings[GamepadButton::East.into()].target = GamepadButton::East.into();
    let mut engine = default_engine(bindings);
    for bits in [0x68, 0x28, 0x48] {
        input.as_bytes_mut()[8] = bits;
        assert_eq!(process(&mut engine, &input, 0).as_bytes()[8], 0x48);
    }
    input.as_bytes_mut()[8] = 8;
    assert_eq!(process(&mut engine, &input, 0).as_bytes()[8], 8);
}

#[test]
fn dpad_opposites_cancel_per_axis_and_diagonals_remain() {
    let mut bindings = identity();
    bindings[GamepadButton::South.into()].target = GamepadButton::DpadUp.into();
    bindings[GamepadButton::East.into()].target = GamepadButton::DpadDown.into();
    bindings[GamepadButton::West.into()].target = GamepadButton::DpadRight.into();
    let mut input = report();
    input.as_bytes_mut()[8] = 0x78;
    assert_eq!(
        process(&mut default_engine(bindings.clone()), &input, 0).as_bytes()[8],
        2
    );
    input.as_bytes_mut()[8] = 0x38;
    assert_eq!(
        process(&mut default_engine(bindings), &input, 0).as_bytes()[8],
        1
    );
}

#[test]
fn toggle_and_turbo_follow_edges_time_and_release() {
    let mut bindings = identity();
    bindings[GamepadButton::LeftPaddle.into()].target = GamepadButton::South.into();
    bindings[GamepadButton::LeftPaddle.into()].toggle = true;
    bindings[GamepadButton::LeftPaddle.into()].turbo = true;
    let mut engine = default_engine(bindings.clone());
    let mut input = report();
    input.set_button(GamepadButton::LeftPaddle, true);
    for (time, expected) in [(0, true), (49, true), (50, false), (100, true)] {
        assert_eq!(
            process(&mut engine, &input, time).pressed(GamepadButton::South),
            expected
        );
    }
    input.set_button(GamepadButton::LeftPaddle, false);
    assert!(process(&mut engine, &input, 120).pressed(GamepadButton::South));
    input.set_button(GamepadButton::LeftPaddle, true);
    assert!(!process(&mut engine, &input, 130).pressed(GamepadButton::South));
    assert!(!process(&mut engine, &input, 200).pressed(GamepadButton::South));

    bindings[GamepadButton::LeftPaddle.into()].toggle = false;
    engine.replace(bindings, &TouchpadConfig::default());
    assert!(process(&mut engine, &input, 300).pressed(GamepadButton::South));
    input.set_button(GamepadButton::LeftPaddle, false);
    assert!(!process(&mut engine, &input, 301).pressed(GamepadButton::South));
}

#[test]
fn reload_clears_latches_without_treating_a_held_source_as_a_new_press() {
    let mut bindings = identity();
    bindings[GamepadButton::South.into()].toggle = true;
    let mut engine = default_engine(bindings.clone());
    let mut input = report();
    input.set_button(GamepadButton::South, true);
    assert!(process(&mut engine, &input, 0).pressed(GamepadButton::South));
    bindings[GamepadButton::South.into()].target = GamepadButton::East.into();
    engine.replace(bindings, &TouchpadConfig::default());
    let output = process(&mut engine, &input, 1);
    assert!(!output.pressed(GamepadButton::South));
    assert!(!output.pressed(GamepadButton::East));
    input.set_button(GamepadButton::South, false);
    process(&mut engine, &input, 2);
    input.set_button(GamepadButton::South, true);
    assert!(process(&mut engine, &input, 3).pressed(GamepadButton::East));
}

#[test]
fn triggers_keep_analog_travel_and_mix_with_digital_and_latched_sources() {
    let mut bindings = identity();
    bindings[GamepadButton::LeftTrigger.into()].target = GamepadButton::RightTrigger.into();
    bindings[GamepadButton::RightTrigger.into()].target = GamepadButton::LeftTrigger.into();
    let mut input = report();
    input.as_bytes_mut()[5] = 7;
    input.as_bytes_mut()[6] = 190;
    input.set_button(GamepadButton::RightTrigger, true);
    let output = process(&mut default_engine(bindings.clone()), &input, 0);
    assert_eq!(&output.as_bytes()[5..=6], &[190, 7]);
    assert!(output.pressed(GamepadButton::LeftTrigger));
    assert!(!output.pressed(GamepadButton::RightTrigger));

    bindings[GamepadButton::South.into()].target = GamepadButton::LeftTrigger.into();
    input.set_button(GamepadButton::South, true);
    let output = process(&mut default_engine(bindings.clone()), &input, 0);
    assert_eq!(output.as_bytes()[5], 255);

    bindings[GamepadButton::South.into()] = ButtonBinding::identity(GamepadButton::South);
    bindings[GamepadButton::RightTrigger.into()].toggle = true;
    let mut engine = default_engine(bindings);
    process(&mut engine, &input, 0);
    input.as_bytes_mut()[6] = 0;
    input.set_button(GamepadButton::RightTrigger, false);
    let output = process(&mut engine, &input, 1);
    assert_eq!(output.as_bytes()[5], 190);
    assert!(output.pressed(GamepadButton::LeftTrigger));
}

#[test]
fn turbo_period_requires_both_press_and_release_intervals() {
    let mut binding = ButtonBinding::identity(GamepadButton::South);
    for invalid in [0, 1] {
        binding.turbo_interval_ms = invalid;
        assert!(binding.validate().is_err());
    }
    binding.turbo_interval_ms = 2;
    assert!(binding.validate().is_ok());
}

#[test]
fn keyboard_targets_merge_sources_and_preserve_unmapped_dualsense_controls() {
    let device = padnorm_gamepad::models::find("dualsense").unwrap();
    let mut profile = Layer::for_device(device);
    for button in [
        GamepadButton::South,
        GamepadButton::East,
        GamepadButton::LeftTrigger,
    ] {
        profile.buttons.get_mut(&button).unwrap().target = Target::Keyboard {
            keyboard: KeyboardKey::N,
        };
    }
    layered(profile.clone())
        .validate_for_device(device)
        .unwrap();
    let mut mapper = Mapper::new(
        layered(profile),
        device.input_capabilities(),
        Default::default(),
    );
    for (cross, circle, travel, trigger_pressed) in [
        (true, false, 0, false),
        (true, true, 0, false),
        (false, true, 0, false),
        (false, false, 0, false),
        (false, false, 210, true),
        (false, false, 30, false),
    ] {
        let mut bytes = std::array::from_fn(|index| (index * 3 + 7) as u8);
        bytes[0] = 1;
        bytes[5] = travel;
        bytes[6] = 0;
        bytes[8] = 8 | if cross { 0x20 } else { 0 } | if circle { 0x40 } else { 0 };
        bytes[9] = if trigger_pressed { 4 } else { 0 };
        bytes[10] = 0x04;
        bytes[33] |= 0x80;
        bytes[37] |= 0x80;
        let input = DualSenseInputReport::from_bytes(bytes).unwrap();
        let output = apply(&mut mapper, &input, device.input_buttons);
        assert_eq!(
            mapper.keyboard_state().pressed(KeyboardKey::N),
            cross || circle || trigger_pressed
        );
        bytes[5] = 0;
        bytes[8] = 8;
        bytes[9] = 0;
        assert_eq!(output.as_bytes(), &bytes);
    }
}

#[test]
fn keyboard_reload_releases_expected_state_without_toggling_a_held_source() {
    let device = padnorm_gamepad::models::find("dualsense").unwrap();
    let mut profile = Layer::for_device(device);
    profile
        .buttons
        .get_mut(&GamepadButton::South)
        .unwrap()
        .target = Target::Keyboard {
        keyboard: KeyboardKey::N,
    };
    let mut mapper = Mapper::new(
        layered(profile.clone()),
        device.input_capabilities(),
        Default::default(),
    );
    let mut bytes = [0; 64];
    bytes[0] = 1;
    bytes[8] = 0x28;
    bytes[33] = 0x80;
    bytes[37] = 0x80;
    let held = DualSenseInputReport::from_bytes(bytes).unwrap();
    apply(&mut mapper, &held, device.input_buttons);
    assert!(mapper.keyboard_state().pressed(KeyboardKey::N));
    profile
        .buttons
        .get_mut(&GamepadButton::South)
        .unwrap()
        .toggle = true;
    mapper.replace(layered(profile));
    assert_eq!(mapper.keyboard_state(), KeyboardState::default());
    apply(&mut mapper, &held, device.input_buttons);
    assert!(!mapper.keyboard_state().pressed(KeyboardKey::N));
    bytes[8] = 8;
    apply(
        &mut mapper,
        &DualSenseInputReport::from_bytes(bytes).unwrap(),
        device.input_buttons,
    );
    apply(&mut mapper, &held, device.input_buttons);
    assert!(mapper.keyboard_state().pressed(KeyboardKey::N));
    mapper.replace(layered(Layer::for_device(device)));
    assert_eq!(mapper.keyboard_state(), KeyboardState::default());
    assert_eq!(apply(&mut mapper, &held, device.input_buttons), held);
}

#[test]
fn mouse_targets_roundtrip_merge_sources_and_consume_only_mapped_ds_fields() {
    let device = padnorm_gamepad::models::find("dualsense").unwrap();
    let original = Layer::for_device(device).to_yaml().unwrap();
    for &action in MouseAction::ALL {
        let mut profile = Layer::for_device(device);
        for button in [
            GamepadButton::South,
            GamepadButton::East,
            GamepadButton::LeftTrigger,
        ] {
            profile.buttons.get_mut(&button).unwrap().target = Target::Mouse { mouse: action };
        }
        let yaml = profile.to_yaml().unwrap();
        assert_eq!(Layer::parse_for_device(&yaml, device).unwrap(), profile);
        let mut mapper = Mapper::new(
            layered(profile),
            device.input_capabilities(),
            Default::default(),
        );
        for (cross, circle, travel, trigger) in [
            (true, false, 0, false),
            (true, true, 0, false),
            (false, true, 0, false),
            (false, false, 0, false),
            (false, false, 210, true),
            (false, false, 30, false),
        ] {
            let mut input = report();
            input.set_button(GamepadButton::South, cross);
            input.set_button(GamepadButton::East, circle);
            input.as_bytes_mut()[5] = travel;
            input.as_bytes_mut()[9] = if trigger { 4 } else { 0 };
            let output = apply(&mut mapper, &input, device.input_buttons);
            let expected = cross || circle || trigger;
            for &other in MouseAction::ALL {
                assert_eq!(
                    mapper.mouse_state().pressed(other),
                    expected && other == action
                );
            }
            assert_eq!(mapper.keyboard_state(), KeyboardState::default());
            input.set_button(GamepadButton::South, false);
            input.set_button(GamepadButton::East, false);
            input.as_bytes_mut()[5] = 0;
            input.as_bytes_mut()[9] = 0;
            assert_eq!(output, input);
        }
    }
    for target in [
        "target: {mouse: unknown}",
        "target: {mouse: left, keyboard: w}",
        "target: {keyboard: n, mouse: left}",
        "target: {mouse: left, mouse: right}",
        "target: {mouse: left, unknown: true}",
        "target: {}",
    ] {
        assert!(
            Layer::parse_for_device(
                &original.replacen("target:\n      gamepad: south", target, 1),
                device
            )
            .is_err()
        );
    }
}

#[test]
fn mouse_targets_reuse_turbo_toggle_touch_and_release_on_reload() {
    let target = Target::Mouse {
        mouse: MouseAction::WheelUp,
    };
    let mut bindings = identity();
    bindings[GamepadButton::South.into()] = ButtonBinding {
        target,
        turbo: true,
        toggle: true,
        ..ButtonBinding::identity(GamepadButton::South)
    };
    let mut engine = default_engine(bindings);
    let mut input = report();
    for (time, down, expected) in [
        (0, true, true),
        (49, true, true),
        (50, true, false),
        (100, true, true),
        (110, false, true),
        (150, false, false),
        (200, true, false),
    ] {
        input.set_button(GamepadButton::South, down);
        let (_, keyboard, mouse) =
            engine.process(&input, [0; 2], [false; 2], Duration::from_millis(time));
        assert_eq!(mouse.pressed(MouseAction::WheelUp), expected, "{time}ms");
        assert_eq!(keyboard, KeyboardState::default());
    }

    let device = padnorm_gamepad::models::find("dualsense").unwrap();
    let mut profile = Layer::for_device(device);
    profile
        .buttons
        .get_mut(&GamepadButton::South)
        .unwrap()
        .target = Target::Mouse {
        mouse: MouseAction::Left,
    };
    profile.touchpad_mut().unwrap().whole.touch = Some(ButtonBinding::identity(Target::Mouse {
        mouse: MouseAction::X1,
    }));
    let mut mapper = Mapper::new(
        layered(profile.clone()),
        device.input_capabilities(),
        Default::default(),
    );
    let mut input = report();
    input.set_button(GamepadButton::South, true);
    set_contacts(&mut input, [Some(100), None]);
    let output = apply(&mut mapper, &input, device.input_buttons);
    assert!(mapper.mouse_state().pressed(MouseAction::Left));
    assert!(mapper.mouse_state().pressed(MouseAction::X1));
    assert_ne!(output.as_bytes()[33] & 0x80, 0);

    profile
        .buttons
        .get_mut(&GamepadButton::South)
        .unwrap()
        .toggle = true;
    profile.touchpad_mut().unwrap().whole.touch = None;
    mapper.replace(layered(profile));
    assert_eq!(mapper.mouse_state(), MouseState::default());
    apply(&mut mapper, &input, device.input_buttons);
    assert_eq!(mapper.mouse_state(), MouseState::default());
    input.set_button(GamepadButton::South, false);
    apply(&mut mapper, &input, device.input_buttons);
    input.set_button(GamepadButton::South, true);
    apply(&mut mapper, &input, device.input_buttons);
    assert!(mapper.mouse_state().pressed(MouseAction::Left));
    mapper.replace(layered(Layer::for_device(device)));
    assert_eq!(mapper.mouse_state(), MouseState::default());
    assert_eq!(apply(&mut mapper, &input, device.input_buttons), input);
}

#[test]
fn standard_dualsense_does_not_encode_edge_buttons() {
    let device = padnorm_gamepad::models::find("dualsense").unwrap();
    let mut profile = Layer::for_device(device);
    profile
        .buttons
        .get_mut(&GamepadButton::South)
        .unwrap()
        .target = GamepadButton::East.into();
    layered(profile.clone())
        .validate_for_device(device)
        .unwrap();
    let mut mapper = Mapper::new(
        layered(profile),
        device.input_capabilities(),
        Default::default(),
    );
    let mut input = report();
    input.as_bytes_mut()[8] = 0x28;
    input.as_bytes_mut()[10] = 0xf0;
    let output = apply(&mut mapper, &input, device.input_buttons);
    assert!(output.pressed(GamepadButton::East));
    assert_eq!(output.as_bytes()[10] & 0xf0, 0);
}

#[test]
fn changing_trigger_threshold_does_not_create_a_toggle_press() {
    let device = edge_model();
    let mut profile = Layer::for_device(device);
    profile
        .edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
        .trigger_mut()
        .actuation = Some(80.0);
    let binding = profile
        .buttons
        .get_mut(&GamepadButton::LeftTrigger)
        .unwrap();
    binding.target = GamepadButton::South.into();
    binding.toggle = true;
    let mut mapper = Mapper::new(
        layered(profile.clone()),
        device.input_capabilities(),
        Default::default(),
    );
    let mut bytes = [0; 64];
    bytes[0] = 1;
    bytes[8] = 8;
    bytes[5] = 128;
    let input = DualSenseInputReport::from_bytes(bytes).unwrap();
    assert_eq!(apply_layered(&mut mapper, &input).as_bytes()[8], 8);
    profile
        .edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
        .trigger_mut()
        .actuation = Some(20.0);
    mapper.replace(layered(profile));
    assert_eq!(apply_layered(&mut mapper, &input).as_bytes()[8], 8);
    bytes[5] = 0;
    apply_layered(
        &mut mapper,
        &DualSenseInputReport::from_bytes(bytes).unwrap(),
    );
    assert_eq!(apply_layered(&mut mapper, &input).as_bytes()[8], 0x28);
}

#[test]
fn targets_roundtrip_with_one_explicit_device_field() {
    let device = padnorm_gamepad::models::find("dualsense").unwrap();
    let profile = Layer::for_device(device);
    let yaml = profile.to_yaml().unwrap();
    assert!(yaml.contains("target:\n      gamepad: south"));
    assert_eq!(
        Layer::parse_for_device(&yaml, device)
            .unwrap()
            .to_yaml()
            .unwrap(),
        yaml
    );
    let mapped = yaml.replacen("target:\n      gamepad: south", "target: {keyboard: n}", 1);
    let mapped_profile = Layer::parse_for_device(&mapped, device).unwrap();
    assert_eq!(
        mapped_profile.buttons[&GamepadButton::South].target,
        Target::Keyboard {
            keyboard: KeyboardKey::N,
        }
    );
    assert_eq!(
        Layer::parse_for_device(&mapped_profile.to_yaml().unwrap(), device).unwrap(),
        mapped_profile
    );
    for &key in KeyboardKey::ALL {
        let mut mapped = profile.clone();
        mapped
            .buttons
            .get_mut(&GamepadButton::South)
            .unwrap()
            .target = Target::Keyboard { keyboard: key };
        assert_eq!(
            Layer::parse_for_device(&mapped.to_yaml().unwrap(), device).unwrap(),
            mapped,
            "{key:?}"
        );
    }
    for target in [
        "target: {keyboard: unknown_key}",
        "target: {keyboard: n, gamepad: south}",
        "target: {keyboard: n, unknown: true}",
        "target: cross",
        "target: n",
    ] {
        assert!(
            Layer::parse_for_device(
                &yaml.replacen("target:\n      gamepad: south", target, 1),
                device
            )
            .is_err()
        );
    }
}

#[test]
fn plugin_bound_touchpad_contact_does_not_set_the_click_bit() {
    use std::sync::Arc;

    use padnorm_plugin_api::ButtonState;
    use padnorm_plugin_api::OutputFrame;

    let device = edge_model();
    let mut registry = crate::plugins::Registry::default();
    registry
        .register(serde_saphyr::from_str(
            "id: touch\nguid: 00000000-0000-4000-8000-00000000000c\nname: {en: Touch}\nbuttons: [{id: contact, name: {en: Contact}}]",
        ).unwrap())
        .unwrap();
    let mut profile = Profile::for_device(device);
    profile.layers[0].touchpad_mut().unwrap().whole.touch =
        Some(ButtonBinding::identity(Target::Plugin {
            plugin: registry.button_targets()[0].clone(),
        }));
    let mut mapper = Mapper::new(profile, device.input_capabilities(), Arc::new(registry));
    let mut input = report();
    set_contacts(&mut input, [Some(100), None]);
    let output = apply_layered(&mut mapper, &input);
    assert!(!output.pressed(GamepadButton::TouchpadClick));
    assert_ne!(output.as_bytes()[33] & 0x80, 0);
    assert!(mapper.plugin_inputs()[0].frame.touchpad.is_some());

    let mut contribution = OutputFrame::default();
    contribution.buttons.insert(
        "contact".into(),
        ButtonState {
            pressed: true,
            value: 255,
        },
    );
    let output = mapper.remix(&[contribution]);
    assert!(encode(&input, device.input_buttons, &output).pressed(GamepadButton::TouchpadClick));
    assert!(
        !mapper
            .remix(&[])
            .button(GamepadButton::TouchpadClick)
            .pressed
    );

    input.set_button(GamepadButton::TouchpadClick, true);
    assert!(apply_layered(&mut mapper, &input).pressed(GamepadButton::TouchpadClick));
}

#[test]
fn viiper_state_keeps_touch_positions_and_calibrated_motion() {
    use std::mem::offset_of;
    use std::mem::size_of;

    assert_eq!(size_of::<DeviceState>(), 36);
    assert_eq!(offset_of!(DeviceState, contacts), 12);
    assert_eq!(offset_of!(DeviceState, gyro), 24);
    let device = edge_model();
    let mut mapper = Mapper::new(
        Profile::for_device(device),
        device.input_capabilities(),
        Default::default(),
    );
    let sample = Sample {
        contacts: [Some([0.25, 0.75]), Some([0.75, 0.5])],
        gyro: [std::f32::consts::PI, 0.0, 0.0],
        accel: [0.0, 9.80665, -9.80665],
        ..Sample::default()
    };
    let mut output = mapper.apply(sample.input, &[]);
    output.suppress_touch = [true, false];
    let state = from_mapped(device.default_output.output_buttons(), &output, &sample);
    assert_eq!(
        state.contacts,
        [
            Contact {
                x: 480,
                y: 803,
                active: 0
            },
            Contact {
                x: 1440,
                y: 535,
                active: 1
            },
        ]
    );
    assert_eq!(state.gyro, [2949, 0, 0]);
    assert_eq!(state.accel, [0, 8192, -8192]);
}
