//! DualSense映射行为回归，覆盖协议字段保真、输入边沿与跨设备输出。

use super::super::touchpad::TouchpadRegionConfig;
use super::{ButtonEngine as DualSenseButtonEngine, Mapper as DualSenseMapper};
use crate::devices::gamepad::sony::dualsense::{InputReport as DualSenseInputReport, buttons};
use crate::devices::gamepad::sony::dualsense_edge::buttons::edge;
use crate::mapping::{
    ButtonBinding, Output, SOURCE_COUNT, Target,
    dualsense::{Button as DualSenseButton, Profile as DualSenseProfile, TouchpadConfig},
    keyboard::{Key as KeyboardKey, State as KeyboardState},
    mouse::{Action as MouseAction, State as MouseState},
};
use std::time::Duration;

impl DualSenseButtonEngine {
    /// 新规则释放旧锁存；扳机边沿按新轴配置在最近原始输入上的计算结果建立基线。
    fn replace(
        &mut self,
        bindings: [ButtonBinding; DualSenseButton::COUNT],
        touchpad: &TouchpadConfig,
        trigger_pressed: [bool; 2],
    ) {
        let bindings = Self::source_bindings(bindings, touchpad);
        self.bindings = bindings;
        self.identity = Self::is_identity(&bindings);
        let mut previous = self.pressed;
        previous[DualSenseButton::L2.index()] = trigger_pressed[0];
        previous[DualSenseButton::R2.index()] = trigger_pressed[1];
        self.reset(&previous);
    }

    fn process(
        &mut self,
        input: &DualSenseInputReport,
        trigger_values: [u8; 2],
        trigger_pressed: [bool; 2],
        now: Duration,
    ) -> (DualSenseInputReport, KeyboardState, MouseState) {
        let mut external = Output::default();
        self.prepare(input, trigger_pressed);
        let triggers = std::array::from_fn(|index| (trigger_values[index], trigger_pressed[index]));
        self.process_prepared(triggers, now, &[false; SOURCE_COUNT]);
        let output = self.merge_prepared(input, triggers, &[false; SOURCE_COUNT], &mut external);
        (output, external.keyboard, external.mouse)
    }
}

fn layered(profile: DualSenseProfile) -> crate::mapping::Profile {
    crate::mapping::Profile {
        layers: std::array::from_fn(|_| crate::mapping::Layer::DualSense(profile.clone())),
    }
}

fn apply_layered(
    mapper: &mut crate::mapping::Mapper,
    input: &DualSenseInputReport,
) -> DualSenseInputReport {
    let crate::devices::gamepad::InputReport::DualSense(output) =
        mapper.apply(&crate::devices::gamepad::InputReport::DualSense(*input))
    else {
        panic!("预期DS报告")
    };
    output
}

impl DualSenseMapper {
    fn apply(&mut self, input: &DualSenseInputReport) -> DualSenseInputReport {
        self.prepare(input);
        self.apply_prepared(input, &[false; SOURCE_COUNT], &mut Output::default())
    }
}

fn identity() -> [ButtonBinding; DualSenseButton::COUNT] {
    DualSenseButton::ALL.map(ButtonBinding::identity)
}

fn default_engine(bindings: [ButtonBinding; DualSenseButton::COUNT]) -> DualSenseButtonEngine {
    DualSenseButtonEngine::new(bindings, &TouchpadConfig::default())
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
    engine: &mut DualSenseButtonEngine,
    input: &DualSenseInputReport,
    millis: u64,
) -> DualSenseInputReport {
    engine
        .process(
            input,
            [
                buttons::shoulder::l2::value(input),
                buttons::shoulder::r2::value(input),
            ],
            [
                buttons::shoulder::l2::pressed(input),
                buttons::shoulder::r2::pressed(input),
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
    let binding = &mut bindings[DualSenseButton::Cross.index()];
    binding.target = target;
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
        buttons::face::cross::set(&mut input, down);
        let (output, keyboard, _) =
            engine.process(&input, [0; 2], [false; 2], Duration::from_millis(time));
        assert_eq!(keyboard.pressed(KeyboardKey::N), expected, "{time}ms");
        let mut preserved = input;
        buttons::face::cross::set(&mut preserved, false);
        assert_eq!(output, preserved);
    }

    let mut touchpad = TouchpadConfig::default();
    touchpad.left.touch = Some(ButtonBinding {
        target,
        ..ButtonBinding::identity(DualSenseButton::TouchpadClick)
    });
    let mut engine = DualSenseButtonEngine::new(identity(), &touchpad);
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
            touch: Some(ButtonBinding::identity(DualSenseButton::Cross)),
            press: Some(ButtonBinding::identity(DualSenseButton::Circle)),
        },
        right: TouchpadRegionConfig {
            touch: Some(ButtonBinding::identity(DualSenseButton::Square)),
            press: Some(ButtonBinding::identity(DualSenseButton::Triangle)),
        },
    };
    let mut engine = DualSenseButtonEngine::new(identity(), &touchpad);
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
        buttons::system::touchpad_click::set(&mut input, press);
        let output = process(&mut engine, &input, 0);
        assert_eq!(output.as_bytes()[8], expected);
        assert!(!buttons::system::touchpad_click::pressed(&output));
        let mut preserved = input;
        if !press {
            preserved.as_bytes_mut()[33] |= 0x80;
            preserved.as_bytes_mut()[37] |= 0x80;
        }
        assert_eq!(&output.as_bytes()[11..], &preserved.as_bytes()[11..]);
    }

    // 从未收到有效触点时没有左右依据，保留普通按压，不能随机触发某一侧。
    let mut engine = DualSenseButtonEngine::new(identity(), &touchpad);
    buttons::system::touchpad_click::set(&mut input, true);
    let output = process(&mut engine, &input, 0);
    assert_eq!(output, input);
}

#[test]
fn touchpad_sources_share_targets_and_reload_does_not_latch_a_held_contact() {
    let mut input = report();
    set_contacts(&mut input, [Some(100), Some(1200)]);
    let mut touchpad = TouchpadConfig::default();
    touchpad.left.touch = Some(ButtonBinding::identity(DualSenseButton::Cross));
    touchpad.right.touch = Some(ButtonBinding::identity(DualSenseButton::Cross));
    let mut engine = DualSenseButtonEngine::new(identity(), &touchpad);
    assert!(DualSenseButton::Cross.pressed(&process(&mut engine, &input, 0)));
    set_contacts(&mut input, [None, Some(1200)]);
    assert!(DualSenseButton::Cross.pressed(&process(&mut engine, &input, 1)));
    set_contacts(&mut input, [None, None]);
    assert!(!DualSenseButton::Cross.pressed(&process(&mut engine, &input, 2)));

    // 默认直通也要记录区域状态，热加载启用切换模式不能制造一次新的接触沿。
    let mut engine = default_engine(identity());
    set_contacts(&mut input, [Some(100), None]);
    process(&mut engine, &input, 3);
    touchpad.left.touch.as_mut().unwrap().toggle = true;
    engine.replace(identity(), &touchpad, [false; 2]);
    assert!(!DualSenseButton::Cross.pressed(&process(&mut engine, &input, 4)));
    set_contacts(&mut input, [None, None]);
    process(&mut engine, &input, 5);
    set_contacts(&mut input, [Some(100), None]);
    assert!(DualSenseButton::Cross.pressed(&process(&mut engine, &input, 6)));
    engine.replace(identity(), &touchpad, [false; 2]);
    assert!(!DualSenseButton::Cross.pressed(&process(&mut engine, &input, 7)));
}

#[test]
fn mapped_touch_consumes_only_its_contact_and_press_keeps_both_original_contacts() {
    let mut touchpad = TouchpadConfig::default();
    touchpad.left.touch = Some(ButtonBinding::identity(DualSenseButton::Cross));
    let mut engine = DualSenseButtonEngine::new(identity(), &touchpad);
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
        buttons::face::cross::set(&mut expected, true);
        expected.as_bytes_mut()[33 + consumed_slot * 4] |= 0x80;
        assert_eq!(process(&mut engine, &input, 0), expected);
        // 后续报告仍从原始触点判断持续接触，不读取已消费输出而误释放。
        assert_eq!(process(&mut engine, &input, 1), expected);

        buttons::system::touchpad_click::set(&mut input, true);
        assert_eq!(process(&mut engine, &input, 2), input);
        buttons::system::touchpad_click::set(&mut input, false);
        assert_eq!(process(&mut engine, &input, 3), expected);
    }
}

#[test]
fn unmapped_touchpad_press_keeps_native_output_and_merges_with_a_mapped_side() {
    let mut touchpad = TouchpadConfig::default();
    let mut engine = DualSenseButtonEngine::new(identity(), &touchpad);
    let mut input = report();
    for positions in [
        [Some(100), None],
        [None, Some(1200)],
        [Some(100), Some(1200)],
        [None, None],
    ] {
        set_contacts(&mut input, positions);
        buttons::system::touchpad_click::set(&mut input, true);
        assert_eq!(process(&mut engine, &input, 0), input);
    }

    touchpad.left.press = Some(ButtonBinding::identity(DualSenseButton::Cross));
    let mut engine = DualSenseButtonEngine::new(identity(), &touchpad);
    for (positions, cross, native) in [
        ([Some(100), None], true, false),
        ([None, Some(1200)], false, true),
        ([Some(100), Some(1200)], true, true),
    ] {
        set_contacts(&mut input, positions);
        let output = process(&mut engine, &input, 0);
        assert_eq!(DualSenseButton::Cross.pressed(&output), cross);
        assert_eq!(buttons::system::touchpad_click::pressed(&output), native);
        assert_eq!(&output.as_bytes()[11..], &input.as_bytes()[11..]);
    }
}

#[test]
fn identity_keeps_all_report_bytes_including_nonstandard_neutral_hats() {
    let mut bindings = identity();
    for binding in &mut bindings {
        binding.turbo_interval_ms = 200;
    }
    let mut touchpad = TouchpadConfig::default();
    touchpad.left.press = Some(ButtonBinding {
        turbo_interval_ms: 300,
        ..ButtonBinding::identity(DualSenseButton::TouchpadClick)
    });
    let mut engine = DualSenseButtonEngine::new(bindings, &touchpad);
    for byte in 0..=255 {
        let mut input = report();
        input.as_bytes_mut()[5] = byte;
        input.as_bytes_mut()[6] = 255 - byte;
        input.as_bytes_mut()[8..=10].fill(byte);
        assert_eq!(process(&mut engine, &input, 0), input);
    }
}

#[test]
fn every_button_can_be_source_and_target_without_modifying_other_fields() {
    let encodings = [
        (DualSenseButton::Cross, 8, 0x20),
        (DualSenseButton::Circle, 8, 0x40),
        (DualSenseButton::Square, 8, 0x10),
        (DualSenseButton::Triangle, 8, 0x80),
        (DualSenseButton::L1, 9, 1),
        (DualSenseButton::R1, 9, 2),
        (DualSenseButton::L2, 9, 4),
        (DualSenseButton::R2, 9, 8),
        (DualSenseButton::L3, 9, 0x40),
        (DualSenseButton::R3, 9, 0x80),
        (DualSenseButton::Create, 9, 0x10),
        (DualSenseButton::Options, 9, 0x20),
        (DualSenseButton::Ps, 10, 1),
        (DualSenseButton::Microphone, 10, 4),
        (DualSenseButton::TouchpadClick, 10, 2),
        (DualSenseButton::LeftFn, 10, 0x10),
        (DualSenseButton::RightFn, 10, 0x20),
        (DualSenseButton::LeftBack, 10, 0x40),
        (DualSenseButton::RightBack, 10, 0x80),
    ];
    for (button, byte, mask) in encodings {
        let mut input = report();
        input.as_bytes_mut()[byte] |= mask;
        let mut bindings = identity();
        bindings[button.index()].target = DualSenseButton::Cross.into();
        let mut touchpad = TouchpadConfig::default();
        if button == DualSenseButton::TouchpadClick {
            touchpad.left.press = Some(bindings[button.index()]);
            touchpad.right.press = Some(bindings[button.index()]);
            bindings[button.index()] = ButtonBinding::identity(button);
        }
        let output = process(
            &mut DualSenseButtonEngine::new(bindings, &touchpad),
            &input,
            0,
        );
        assert!(DualSenseButton::Cross.pressed(&output), "source {button:?}");
        if button != DualSenseButton::Cross {
            assert!(!button.pressed(&output));
        }
        assert_eq!(&output.as_bytes()[11..], &input.as_bytes()[11..]);
        assert_eq!(output.as_bytes()[10] & 8, input.as_bytes()[10] & 8);

        let mut input = report();
        input.as_bytes_mut()[8] |= 0x20;
        let mut bindings = identity();
        bindings[DualSenseButton::Cross.index()].target = button.into();
        let output = process(&mut default_engine(bindings), &input, 0);
        assert_ne!(output.as_bytes()[byte] & mask, 0, "target {button:?}");
    }
    for (button, hat) in [
        (DualSenseButton::DpadUp, 0),
        (DualSenseButton::DpadRight, 2),
        (DualSenseButton::DpadDown, 4),
        (DualSenseButton::DpadLeft, 6),
    ] {
        let mut input = report();
        input.as_bytes_mut()[8] = hat;
        let mut bindings = identity();
        bindings[button.index()].target = DualSenseButton::Cross.into();
        let output = process(&mut default_engine(bindings), &input, 0);
        assert_eq!(output.as_bytes()[8], 0x28);
        input.as_bytes_mut()[8] = 0x28;
        let mut bindings = identity();
        bindings[DualSenseButton::Cross.index()].target = button.into();
        let output = process(&mut default_engine(bindings), &input, 0);
        assert_eq!(output.as_bytes()[8], hat);
    }
}

#[test]
fn swap_is_not_cascaded_and_many_to_one_keeps_other_sources_pressed() {
    let mut bindings = identity();
    bindings[DualSenseButton::Cross.index()].target = DualSenseButton::Circle.into();
    bindings[DualSenseButton::Circle.index()].target = DualSenseButton::Cross.into();
    let mut input = report();
    input.as_bytes_mut()[8] = 0x28;
    assert_eq!(
        process(&mut default_engine(bindings), &input, 0).as_bytes()[8],
        0x48
    );

    bindings[DualSenseButton::Circle.index()].target = DualSenseButton::Circle.into();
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
    bindings[DualSenseButton::Cross.index()].target = DualSenseButton::DpadUp.into();
    bindings[DualSenseButton::Circle.index()].target = DualSenseButton::DpadDown.into();
    bindings[DualSenseButton::Square.index()].target = DualSenseButton::DpadRight.into();
    let mut input = report();
    input.as_bytes_mut()[8] = 0x78;
    assert_eq!(
        process(&mut default_engine(bindings), &input, 0).as_bytes()[8],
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
    bindings[DualSenseButton::LeftBack.index()].target = DualSenseButton::Cross.into();
    bindings[DualSenseButton::LeftBack.index()].toggle = true;
    bindings[DualSenseButton::LeftBack.index()].turbo = true;
    let mut engine = default_engine(bindings);
    let mut input = report();
    edge::left_back::set(&mut input, true);
    for (time, expected) in [(0, true), (49, true), (50, false), (100, true)] {
        assert_eq!(
            DualSenseButton::Cross.pressed(&process(&mut engine, &input, time)),
            expected
        );
    }
    edge::left_back::set(&mut input, false);
    assert!(DualSenseButton::Cross.pressed(&process(&mut engine, &input, 120)));
    edge::left_back::set(&mut input, true);
    assert!(!DualSenseButton::Cross.pressed(&process(&mut engine, &input, 130)));
    assert!(!DualSenseButton::Cross.pressed(&process(&mut engine, &input, 200)));

    bindings[DualSenseButton::LeftBack.index()].toggle = false;
    engine.replace(bindings, &TouchpadConfig::default(), [false, false]);
    assert!(DualSenseButton::Cross.pressed(&process(&mut engine, &input, 300)));
    edge::left_back::set(&mut input, false);
    assert!(!DualSenseButton::Cross.pressed(&process(&mut engine, &input, 301)));
}

#[test]
fn reload_clears_latches_without_treating_a_held_source_as_a_new_press() {
    let mut bindings = identity();
    bindings[DualSenseButton::Cross.index()].toggle = true;
    let mut engine = default_engine(bindings);
    let mut input = report();
    buttons::face::cross::set(&mut input, true);
    assert!(DualSenseButton::Cross.pressed(&process(&mut engine, &input, 0)));
    bindings[DualSenseButton::Cross.index()].target = DualSenseButton::Circle.into();
    engine.replace(bindings, &TouchpadConfig::default(), [false, false]);
    let output = process(&mut engine, &input, 1);
    assert!(!DualSenseButton::Cross.pressed(&output));
    assert!(!DualSenseButton::Circle.pressed(&output));
    buttons::face::cross::set(&mut input, false);
    process(&mut engine, &input, 2);
    buttons::face::cross::set(&mut input, true);
    assert!(DualSenseButton::Circle.pressed(&process(&mut engine, &input, 3)));
}

#[test]
fn triggers_keep_analog_travel_and_mix_with_digital_and_latched_sources() {
    let mut bindings = identity();
    bindings[DualSenseButton::L2.index()].target = DualSenseButton::R2.into();
    bindings[DualSenseButton::R2.index()].target = DualSenseButton::L2.into();
    let mut input = report();
    buttons::shoulder::l2::set_value(&mut input, 7);
    buttons::shoulder::r2::set_value(&mut input, 190);
    buttons::shoulder::r2::set(&mut input, true);
    let output = process(&mut default_engine(bindings), &input, 0);
    assert_eq!(&output.as_bytes()[5..=6], &[190, 7]);
    assert!(buttons::shoulder::l2::pressed(&output));
    assert!(!buttons::shoulder::r2::pressed(&output));

    bindings[DualSenseButton::Cross.index()].target = DualSenseButton::L2.into();
    buttons::face::cross::set(&mut input, true);
    let output = process(&mut default_engine(bindings), &input, 0);
    assert_eq!(buttons::shoulder::l2::value(&output), 255);

    bindings[DualSenseButton::Cross.index()] = ButtonBinding::identity(DualSenseButton::Cross);
    bindings[DualSenseButton::R2.index()].toggle = true;
    let mut engine = default_engine(bindings);
    process(&mut engine, &input, 0);
    buttons::shoulder::r2::set_value(&mut input, 0);
    buttons::shoulder::r2::set(&mut input, false);
    let output = process(&mut engine, &input, 1);
    assert_eq!(buttons::shoulder::l2::value(&output), 190);
    assert!(buttons::shoulder::l2::pressed(&output));
}

#[test]
fn turbo_period_requires_both_press_and_release_intervals() {
    let mut binding = ButtonBinding::identity(DualSenseButton::Cross);
    for invalid in [0, 1] {
        binding.turbo_interval_ms = invalid;
        assert!(binding.validate().is_err());
    }
    binding.turbo_interval_ms = 2;
    assert!(binding.validate().is_ok());
}

#[test]
fn keyboard_targets_merge_sources_and_consume_ds_bits_without_changing_other_fields() {
    let device = crate::devices::gamepad::find("dualsense_5").unwrap();
    let mut profile = DualSenseProfile::for_device(device);
    for button in [
        DualSenseButton::Cross,
        DualSenseButton::Circle,
        DualSenseButton::L2,
    ] {
        profile.buttons.get_mut(&button).unwrap().target = Target::Keyboard {
            keyboard: KeyboardKey::N,
        };
    }
    profile.validate_for_device(device).unwrap();
    let mut mapper = crate::mapping::Mapper::new(layered(profile));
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
        bytes[10] = 0xf8;
        bytes[33] |= 0x80;
        bytes[37] |= 0x80;
        let input = DualSenseInputReport::from_bytes(bytes).unwrap();
        let output = apply_layered(&mut mapper, &input);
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
    let device = crate::devices::gamepad::find("dualsense_5").unwrap();
    let mut profile = DualSenseProfile::for_device(device);
    profile
        .buttons
        .get_mut(&DualSenseButton::Cross)
        .unwrap()
        .target = Target::Keyboard {
        keyboard: KeyboardKey::N,
    };
    let mut mapper = crate::mapping::Mapper::new(layered(profile.clone()));
    let mut bytes = [0; 64];
    bytes[0] = 1;
    bytes[8] = 0x28;
    bytes[33] = 0x80;
    bytes[37] = 0x80;
    let held = DualSenseInputReport::from_bytes(bytes).unwrap();
    apply_layered(&mut mapper, &held);
    assert!(mapper.keyboard_state().pressed(KeyboardKey::N));
    profile
        .buttons
        .get_mut(&DualSenseButton::Cross)
        .unwrap()
        .toggle = true;
    mapper.replace(layered(profile));
    assert_eq!(mapper.keyboard_state(), KeyboardState::default());
    apply_layered(&mut mapper, &held);
    assert!(!mapper.keyboard_state().pressed(KeyboardKey::N));
    bytes[8] = 8;
    apply_layered(
        &mut mapper,
        &DualSenseInputReport::from_bytes(bytes).unwrap(),
    );
    apply_layered(&mut mapper, &held);
    assert!(mapper.keyboard_state().pressed(KeyboardKey::N));
    mapper.replace(layered(DualSenseProfile::for_device(device)));
    assert_eq!(mapper.keyboard_state(), KeyboardState::default());
    assert_eq!(apply_layered(&mut mapper, &held), held);
}

#[test]
fn mouse_targets_roundtrip_merge_sources_and_consume_only_mapped_ds_fields() {
    let device = crate::devices::gamepad::find("dualsense_5").unwrap();
    let original = DualSenseProfile::for_device(device).to_yaml().unwrap();
    for &action in MouseAction::ALL {
        let mut profile = DualSenseProfile::for_device(device);
        for button in [
            DualSenseButton::Cross,
            DualSenseButton::Circle,
            DualSenseButton::L2,
        ] {
            profile.buttons.get_mut(&button).unwrap().target = Target::Mouse { mouse: action };
        }
        let yaml = profile.to_yaml().unwrap();
        assert_eq!(
            DualSenseProfile::parse_for_device(&yaml, device).unwrap(),
            profile
        );
        let mut mapper = crate::mapping::Mapper::new(layered(profile));
        for (cross, circle, travel, trigger) in [
            (true, false, 0, false),
            (true, true, 0, false),
            (false, true, 0, false),
            (false, false, 0, false),
            (false, false, 210, true),
            (false, false, 30, false),
        ] {
            let mut input = report();
            buttons::face::cross::set(&mut input, cross);
            buttons::face::circle::set(&mut input, circle);
            input.as_bytes_mut()[5] = travel;
            input.as_bytes_mut()[9] = if trigger { 4 } else { 0 };
            let output = apply_layered(&mut mapper, &input);
            let expected = cross || circle || trigger;
            for &other in MouseAction::ALL {
                assert_eq!(
                    mapper.mouse_state().pressed(other),
                    expected && other == action
                );
            }
            assert_eq!(mapper.keyboard_state(), KeyboardState::default());
            buttons::face::cross::set(&mut input, false);
            buttons::face::circle::set(&mut input, false);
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
            DualSenseProfile::parse_for_device(
                &original.replacen("target:\n      dualsense: cross", target, 1),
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
    bindings[DualSenseButton::Cross.index()] = ButtonBinding {
        target,
        turbo: true,
        toggle: true,
        ..ButtonBinding::identity(DualSenseButton::Cross)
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
        buttons::face::cross::set(&mut input, down);
        let (_, keyboard, mouse) =
            engine.process(&input, [0; 2], [false; 2], Duration::from_millis(time));
        assert_eq!(mouse.pressed(MouseAction::WheelUp), expected, "{time}ms");
        assert_eq!(keyboard, KeyboardState::default());
    }

    let device = crate::devices::gamepad::find("dualsense_5").unwrap();
    let mut profile = DualSenseProfile::for_device(device);
    profile
        .buttons
        .get_mut(&DualSenseButton::Cross)
        .unwrap()
        .target = Target::Mouse {
        mouse: MouseAction::Left,
    };
    profile.touchpad.left.touch = Some(ButtonBinding::identity(Target::Mouse {
        mouse: MouseAction::X1,
    }));
    let mut mapper = crate::mapping::Mapper::new(layered(profile.clone()));
    let mut input = report();
    buttons::face::cross::set(&mut input, true);
    set_contacts(&mut input, [Some(100), None]);
    let output = apply_layered(&mut mapper, &input);
    assert!(mapper.mouse_state().pressed(MouseAction::Left));
    assert!(mapper.mouse_state().pressed(MouseAction::X1));
    assert_ne!(output.as_bytes()[33] & 0x80, 0);

    profile
        .buttons
        .get_mut(&DualSenseButton::Cross)
        .unwrap()
        .toggle = true;
    profile.touchpad.left.touch = None;
    mapper.replace(layered(profile));
    assert_eq!(mapper.mouse_state(), MouseState::default());
    apply_layered(&mut mapper, &input);
    assert_eq!(mapper.mouse_state(), MouseState::default());
    buttons::face::cross::set(&mut input, false);
    apply_layered(&mut mapper, &input);
    buttons::face::cross::set(&mut input, true);
    apply_layered(&mut mapper, &input);
    assert!(mapper.mouse_state().pressed(MouseAction::Left));
    mapper.replace(layered(DualSenseProfile::for_device(device)));
    assert_eq!(mapper.mouse_state(), MouseState::default());
    assert_eq!(apply_layered(&mut mapper, &input), input);
}

#[test]
fn identity_preserves_complete_reports() {
    for id in ["dualsense_edge", "dualsense_5"] {
        let mut mapper = DualSenseMapper::new(DualSenseProfile::for_device(
            crate::devices::gamepad::find(id).unwrap(),
        ));
        for sample in 0..=255u8 {
            let mut bytes = std::array::from_fn(|index| sample.wrapping_add(index as u8));
            bytes[0] = 1;
            let input = DualSenseInputReport::from_bytes(bytes).unwrap();
            assert_eq!(mapper.apply(&input), input, "{id}");
        }
    }
}

#[test]
fn dualsense_mapping_preserves_undeclared_edge_bits_and_other_fields() {
    let device = crate::devices::gamepad::find("dualsense_5").unwrap();
    let mut profile = DualSenseProfile::for_device(device);
    profile
        .buttons
        .get_mut(&DualSenseButton::Cross)
        .unwrap()
        .target = DualSenseButton::Circle.into();
    profile.validate_for_device(device).unwrap();
    let mut mapper = DualSenseMapper::new(profile);
    for sample in 0..=255u8 {
        let mut bytes = std::array::from_fn(|index| sample.wrapping_add(index as u8));
        bytes[0] = 1;
        bytes[8] = 0x28;
        bytes[10] = sample;
        let input = DualSenseInputReport::from_bytes(bytes).unwrap();
        bytes[8] = 0x48;
        assert_eq!(mapper.apply(&input).as_bytes(), &bytes);
    }
}

#[test]
fn changing_trigger_threshold_does_not_create_a_toggle_press() {
    let mut profile =
        DualSenseProfile::for_device(crate::devices::gamepad::find("dualsense_edge").unwrap());
    profile.left_trigger.actuation = Some(80.0);
    let binding = profile.buttons.get_mut(&DualSenseButton::L2).unwrap();
    binding.target = DualSenseButton::Cross.into();
    binding.toggle = true;
    let mut mapper = crate::mapping::Mapper::new(layered(profile.clone()));
    let mut bytes = [0; 64];
    bytes[0] = 1;
    bytes[8] = 8;
    bytes[5] = 128;
    let input = DualSenseInputReport::from_bytes(bytes).unwrap();
    assert_eq!(apply_layered(&mut mapper, &input).as_bytes()[8], 8);
    profile.left_trigger.actuation = Some(20.0);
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
    let device = crate::devices::gamepad::find("dualsense_5").unwrap();
    let profile = DualSenseProfile::for_device(device);
    let yaml = profile.to_yaml().unwrap();
    assert!(yaml.contains("target:\n      dualsense: cross"));
    assert_eq!(
        DualSenseProfile::parse_for_device(&yaml, device)
            .unwrap()
            .to_yaml()
            .unwrap(),
        yaml
    );
    let mapped = yaml.replacen(
        "target:\n      dualsense: cross",
        "target: {keyboard: n}",
        1,
    );
    let mapped_profile = DualSenseProfile::parse_for_device(&mapped, device).unwrap();
    assert_eq!(
        mapped_profile.buttons[&DualSenseButton::Cross].target,
        Target::Keyboard {
            keyboard: KeyboardKey::N,
        }
    );
    assert_eq!(
        DualSenseProfile::parse_for_device(&mapped_profile.to_yaml().unwrap(), device).unwrap(),
        mapped_profile
    );
    for &key in KeyboardKey::ALL {
        let mut mapped = profile.clone();
        mapped
            .buttons
            .get_mut(&DualSenseButton::Cross)
            .unwrap()
            .target = Target::Keyboard { keyboard: key };
        assert_eq!(
            DualSenseProfile::parse_for_device(&mapped.to_yaml().unwrap(), device).unwrap(),
            mapped,
            "{key}"
        );
    }
    for target in [
        "target: {keyboard: unknown_key}",
        "target: {keyboard: n, dualsense: cross}",
        "target: {keyboard: n, unknown: true}",
        "target: cross",
        "target: n",
    ] {
        assert!(
            DualSenseProfile::parse_for_device(
                &yaml.replacen("target:\n      dualsense: cross", target, 1),
                device
            )
            .is_err()
        );
    }
}
