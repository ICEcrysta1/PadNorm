//! Xbox报告映射回归测试。

use padnorm_gamepad::GamepadButton;
use padnorm_gamepad::models::DeviceDefinition;
use padnorm_viiper::test_support::OutputReport;
use padnorm_viiper::test_support::mask;

use crate::mapping::Mapper;
use crate::mapping::Target;
use crate::mapping::gamepad::outputs::tests::xbox_input;
use crate::mapping::keyboard::Key as KeyboardKey;
use crate::settings::profile::Layer;
use crate::settings::profile::Profile;

fn apply(mapper: &mut Mapper, input: &OutputReport) -> OutputReport {
    OutputReport::from_mapped(&mapper.apply(xbox_input(input), &[]))
}

fn device() -> &'static DeviceDefinition {
    padnorm_gamepad::models::find("xbox_360").unwrap()
}

#[test]
fn mapped_button_edges_replace_the_source_in_the_report() {
    let mut profile = Profile::for_device(device());
    profile.layers[0]
        .buttons
        .get_mut(&GamepadButton::South)
        .unwrap()
        .target = GamepadButton::East.into();
    let mut mapper = Mapper::new(profile, device().input_capabilities(), Default::default());
    let mut input = padnorm_gamepad::inputs::Input::default();
    for pressed in [true, false] {
        input.raw.set_control(
            GamepadButton::South,
            padnorm_plugin_api::ButtonState {
                pressed,
                value: if pressed { 255 } else { 0 },
            },
        );
        let report = OutputReport::from_mapped(&mapper.apply(input, &[]));
        assert_eq!(report.buttons & mask(GamepadButton::South), 0);
        assert_eq!(report.buttons & mask(GamepadButton::East) != 0, pressed);
    }
}

#[test]
fn default_preserves_full_precision_and_independent_triggers() {
    let mut mapper = Mapper::new(
        Profile::for_device(device()),
        device().input_capabilities(),
        Default::default(),
    );
    for value in i16::MIN..=i16::MAX {
        let input = OutputReport {
            buttons: 0xf7ff,
            left_stick: [value, value.wrapping_neg()],
            right_stick: [value.wrapping_add(1), value.wrapping_sub(1)],
            left_trigger: value as u8,
            right_trigger: !(value as u8),
            ..Default::default()
        };
        assert_eq!(apply(&mut mapper, &input), input);
    }
}

#[test]
fn mapped_triggers_consume_source_and_reload_uses_held_baseline() {
    fn layered(layer: Layer) -> Profile {
        Profile {
            layers: std::array::from_fn(|_| layer.clone()),
            ..Profile::for_device(device())
        }
    }
    let mut profile = Layer::for_device(device());
    let binding = profile
        .buttons
        .get_mut(&GamepadButton::LeftTrigger)
        .unwrap();
    binding.target = Target::Keyboard {
        keyboard: KeyboardKey::N,
    };
    binding.toggle = true;
    profile
        .edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
        .trigger_mut()
        .actuation = Some(80.0);
    let mut mapper = Mapper::new(
        layered(profile.clone()),
        device().input_capabilities(),
        Default::default(),
    );
    let mut input = OutputReport {
        left_trigger: 128,
        right_trigger: 73,
        ..OutputReport::default()
    };
    let output = apply(&mut mapper, &input);
    assert_eq!(output.left_trigger, 0);
    assert_eq!(output.right_trigger, 73);
    assert!(!mapper.keyboard_state().pressed(KeyboardKey::N));
    profile
        .edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
        .trigger_mut()
        .actuation = Some(20.0);
    mapper.replace(layered(profile));
    apply(&mut mapper, &input);
    assert!(!mapper.keyboard_state().pressed(KeyboardKey::N));
    input.left_trigger = 0;
    apply(&mut mapper, &input);
    input.left_trigger = 128;
    apply(&mut mapper, &input);
    assert!(mapper.keyboard_state().pressed(KeyboardKey::N));
    mapper.replace(Profile::for_device(device()));
    assert!(!mapper.keyboard_state().pressed(KeyboardKey::N));
    assert_eq!(apply(&mut mapper, &input), input);
}
