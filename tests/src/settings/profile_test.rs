use super::*;
use crate::mapping::{Target, system::Button as SystemButton};

#[test]
fn turbo_jitter_roundtrips_for_all_devices_layers_and_touch_regions() {
    let legacy: ButtonBinding =
        serde_saphyr::from_str("target: {keyboard: n}\nturbo: true\nturbo_interval_ms: 100\n")
            .unwrap();
    assert_eq!(legacy.turbo_jitter_ms, 0);
    for device in crate::mapping::gamepad::device::models::DEVICES {
        let mut profile = Profile::for_device(device);
        for layer in &mut profile.layers {
            for button in device.input_buttons {
                if let Some(binding) = layer.binding_mut(*button) {
                    binding.turbo = true;
                    binding.turbo_jitter_ms = 10;
                }
            }
            if let Some(touchpad) = layer.touchpad_mut() {
                let binding = Some(ButtonBinding {
                    turbo_jitter_ms: 10,
                    ..legacy
                });
                touchpad.left.touch = binding;
                touchpad.left.press = binding;
                touchpad.right.touch = binding;
                touchpad.right.press = binding;
            }
        }
        let yaml = profile.to_yaml().unwrap();
        assert_eq!(Profile::parse_for_device(&yaml, device).unwrap(), profile);
    }
}

#[test]
fn layers_roundtrip_and_reject_self_shift_for_all_devices() {
    for device in crate::mapping::gamepad::device::models::DEVICES {
        let mut profile = Profile::for_device(device);
        for (index, &system) in SystemButton::ALL.iter().enumerate() {
            let source = device.input_buttons[0];
            for layer in 0..4 {
                profile.layers[layer].binding_mut(source).unwrap().target =
                    Target::System { system };
                if layer == index {
                    assert!(profile.validate_for_device(device).is_err());
                } else {
                    assert!(profile.validate_for_device(device).is_ok());
                    let yaml = profile.to_yaml().unwrap();
                    assert_eq!(Profile::parse_for_device(&yaml, device).unwrap(), profile);
                    assert!(
                        yaml.contains(&format!("system: {}", system.to_string().to_lowercase()))
                    );
                }
                profile.layers[layer].binding_mut(source).unwrap().target = source.into();
            }
        }
        if profile.layers[0].touchpad().is_some() {
            profile.layers[1].touchpad_mut().unwrap().left.touch =
                Some(ButtonBinding::identity(Target::System {
                    system: SystemButton::Shift1,
                }));
            assert!(profile.validate_for_device(device).is_err());
        }
    }
    for yaml in [
        "{system: shift4}",
        "{system: shift1, keyboard: w}",
        "{system: shift1, system: shift2}",
    ] {
        assert!(serde_saphyr::from_str::<Target>(yaml).is_err());
    }
    let mut binding = ButtonBinding::identity(Target::System {
        system: SystemButton::Shift1,
    });
    binding.turbo = true;
    assert!(binding.validate().is_err());
}

#[test]
fn gamepad_targets_use_one_schema_and_validate_output_capabilities() {
    let xbox = crate::mapping::gamepad::device::models::find("xbox_360").unwrap();
    let mut profile = Profile::for_device(xbox);
    let target = &mut profile.layers[0]
        .buttons
        .get_mut(&GamepadButton::South)
        .unwrap()
        .target;
    *target = GamepadButton::DpadUp.into();
    let yaml = profile.to_yaml().unwrap();
    assert!(yaml.contains("gamepad: dpad_up"));
    assert_eq!(Profile::parse_for_device(&yaml, xbox).unwrap(), profile);
    assert!(
        Profile::parse_for_device(&yaml.replace("gamepad: dpad_up", "xbox: dpad_up"), xbox)
            .is_err()
    );
    profile.layers[0]
        .buttons
        .get_mut(&GamepadButton::South)
        .unwrap()
        .target = GamepadButton::LeftFunction.into();
    assert!(profile.validate_for_device(xbox).is_err());
}

#[test]
fn virtual_target_capability_is_independent_of_physical_buttons() {
    let xbox = crate::mapping::gamepad::device::models::find("xbox_360").unwrap();
    let device = DeviceDefinition {
        input_buttons: &[GamepadButton::South],
        ..*xbox
    };
    let mut profile = Profile::for_device(&device);
    let layer = &mut profile.layers[0];
    assert!(layer.binding(GamepadButton::North).is_none());
    layer.binding_mut(GamepadButton::South).unwrap().target = GamepadButton::North.into();
    profile.validate_for_device(&device).unwrap();
}

fn device() -> &'static DeviceDefinition {
    crate::mapping::gamepad::device::models::find("dualsense_edge").unwrap()
}

fn parse(content: &str) -> io::Result<Profile> {
    Profile::parse_for_device(content, device())
}

#[test]
fn yaml_roundtrip_and_invalid_profiles() {
    let profile = Profile::for_device(device());
    let yaml = serde_saphyr::to_string(&profile).unwrap();
    assert_eq!(parse(&yaml).unwrap(), profile);
    assert!(parse("").is_err());
    assert!(parse(&(yaml.clone() + "unknown: true\n")).is_err());
    let mut missing = profile.clone();
    missing.layers[0].buttons.remove(&GamepadButton::ALL[0]);
    assert!(parse(&serde_saphyr::to_string(&missing).unwrap()).is_err());
    let mut invalid = profile;
    invalid.layers[0].left_stick_mut().inner_deadzone =
        invalid.layers[0].left_stick().outer_deadzone;
    assert!(parse(&serde_saphyr::to_string(&invalid).unwrap()).is_err());
    assert!(
        parse(&yaml.replace("  south:", "  south: {target: {gamepad: east}}\n  south:")).is_err()
    );
}

#[test]
fn device_capabilities_reject_unsupported_sources_and_targets() {
    let edge = device();
    let standard = crate::mapping::gamepad::device::models::find("dualsense_5").unwrap();
    let profile = Profile::for_device(standard);
    assert_eq!(profile.layers[0].buttons.len(), 18);
    assert!(
        !profile.layers[0]
            .buttons
            .contains_key(&GamepadButton::LeftFunction)
    );
    let yaml = serde_saphyr::to_string(&profile).unwrap();
    assert_eq!(Profile::parse_for_device(&yaml, standard).unwrap(), profile);
    assert!(Profile::parse_for_device(&yaml, edge).is_err());
    let edge_yaml = serde_saphyr::to_string(&Profile::for_device(edge)).unwrap();
    assert!(Profile::parse_for_device(&edge_yaml, standard).is_err());

    for button in [
        GamepadButton::LeftFunction,
        GamepadButton::RightFunction,
        GamepadButton::LeftPaddle,
        GamepadButton::RightPaddle,
    ] {
        let mut invalid = profile.clone();
        invalid.layers[0]
            .binding_mut(GamepadButton::South)
            .unwrap()
            .target = button.into();
        assert!(invalid.validate_for_device(standard).is_err());
        let mut invalid = profile.clone();
        invalid.layers[0]
            .buttons
            .insert(button, ButtonBinding::identity(GamepadButton::South));
        assert!(invalid.validate_for_device(standard).is_err());
    }
}

#[test]
fn touchpad_requires_explicit_regions_and_rejects_legacy_sources() {
    let profile = Profile::for_device(device());
    let yaml = serde_saphyr::to_string(&profile).unwrap();
    let legacy_entry =
        "buttons:\n  touchpad_click:\n    target:\n      gamepad: south\n    toggle: true\n";
    let mixed = yaml.replacen("buttons:\n", legacy_entry, 1);
    assert!(parse(&mixed).is_err());
    let missing = &yaml[..yaml.find("touchpad:\n").unwrap()];
    assert!(parse(missing).is_err());
    let legacy = missing.replacen("buttons:\n", legacy_entry, 1);
    assert!(parse(&legacy).is_err());

    let standard = crate::mapping::gamepad::device::models::find("dualsense_5").unwrap();
    let mut invalid = Profile::for_device(standard);
    invalid.layers[0].touchpad_mut().unwrap().left.touch =
        Some(ButtonBinding::identity(GamepadButton::LeftFunction));
    assert!(invalid.validate_for_device(standard).is_err());
    invalid.layers[0].touchpad_mut().unwrap().left.touch = Some(ButtonBinding {
        turbo_interval_ms: 1,
        ..ButtonBinding::identity(GamepadButton::South)
    });
    assert!(invalid.validate_for_device(standard).is_err());
}
