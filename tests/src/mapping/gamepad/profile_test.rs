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
            for button in device.buttons {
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
            let source = device.buttons[0];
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
