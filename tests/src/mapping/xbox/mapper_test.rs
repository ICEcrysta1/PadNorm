//! Xbox报告映射回归测试。

use super::*;
use crate::{devices::gamepad::DeviceDefinition, mapping::keyboard::Key as KeyboardKey};

impl Mapper {
    fn apply(&mut self, input: &InputReport) -> InputReport {
        self.prepare(input);
        self.apply_prepared(input, &[false; SOURCE_COUNT], &mut Output::default())
    }
}

fn device() -> &'static DeviceDefinition {
    crate::devices::gamepad::find("xbox_360").unwrap()
}

#[test]
fn default_preserves_full_precision_and_independent_triggers() {
    let mut mapper = Mapper::new(Profile::for_device(device()));
    for value in i16::MIN..=i16::MAX {
        let input = InputReport {
            buttons: 0xffff,
            left_stick: [value, value.wrapping_neg()],
            right_stick: [value.wrapping_add(1), value.wrapping_sub(1)],
            left_trigger: value as u8,
            right_trigger: !(value as u8),
        };
        assert_eq!(mapper.apply(&input), input);
    }
}

#[test]
fn mapped_triggers_consume_source_and_reload_uses_held_baseline() {
    fn layered(profile: Profile) -> crate::mapping::Profile {
        crate::mapping::Profile {
            layers: std::array::from_fn(|_| crate::mapping::Layer::Xbox(profile.clone())),
        }
    }
    fn apply(mapper: &mut crate::mapping::Mapper, input: &InputReport) -> InputReport {
        let crate::devices::gamepad::InputReport::Xbox(output) =
            mapper.apply(&crate::devices::gamepad::InputReport::Xbox(*input))
        else {
            unreachable!()
        };
        output
    }
    let mut profile = Profile::for_device(device());
    let binding = profile.buttons.get_mut(&Button::Lt).unwrap();
    binding.target = Target::Keyboard {
        keyboard: KeyboardKey::N,
    };
    binding.toggle = true;
    profile.left_trigger.actuation = Some(80.0);
    let mut mapper = crate::mapping::Mapper::new(layered(profile.clone()));
    let mut input = InputReport {
        left_trigger: 128,
        right_trigger: 73,
        ..InputReport::default()
    };
    let output = apply(&mut mapper, &input);
    assert_eq!(output.left_trigger, 0);
    assert_eq!(output.right_trigger, 73);
    assert!(!mapper.keyboard_state().pressed(KeyboardKey::N));
    profile.left_trigger.actuation = Some(20.0);
    mapper.replace(layered(profile));
    apply(&mut mapper, &input);
    assert!(!mapper.keyboard_state().pressed(KeyboardKey::N));
    input.left_trigger = 0;
    apply(&mut mapper, &input);
    input.left_trigger = 128;
    apply(&mut mapper, &input);
    assert!(mapper.keyboard_state().pressed(KeyboardKey::N));
    mapper.replace(layered(Profile::for_device(device())));
    assert!(!mapper.keyboard_state().pressed(KeyboardKey::N));
    assert_eq!(apply(&mut mapper, &input), input);
}
