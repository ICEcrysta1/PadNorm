use super::*;
use crate::mapping::Target;
use crate::mapping::system::Button as SystemButton;

#[test]
fn turbo_jitter_roundtrips_for_all_devices_layers_and_touch_regions() {
    let legacy: ButtonBinding =
        serde_saphyr::from_str("target: {keyboard: n}\nturbo: true\nturbo_interval_ms: 100\n")
            .unwrap();
    assert_eq!(legacy.turbo_jitter_ms, 0);
    for device in padnorm_gamepad::models::DEVICES {
        let mut profile = Profile::for_device(device);
        for layer in &mut profile.layers {
            for button in device.input_capabilities().buttons() {
                if let Some(binding) = layer.binding_mut(button) {
                    binding.turbo = true;
                    binding.turbo_jitter_ms = 10;
                }
            }
            if let Some(touchpad) = layer.touchpad_mut() {
                let binding = Some(ButtonBinding {
                    turbo_jitter_ms: 10,
                    ..legacy.clone()
                });
                touchpad.left.touch = binding.clone();
                touchpad.left.press = binding.clone();
                touchpad.right.touch = binding.clone();
                touchpad.right.press = binding;
            }
        }
        let yaml = profile.to_yaml().unwrap();
        assert_eq!(Profile::parse_for_device(&yaml, device).unwrap(), profile);
    }
}

#[test]
fn layers_roundtrip_and_reject_self_shift_for_all_devices() {
    for device in padnorm_gamepad::models::DEVICES {
        let mut profile = Profile::for_device(device);
        for (index, &system) in SystemButton::ALL.iter().enumerate() {
            let source = device.input_capabilities().buttons().next().unwrap();
            for layer in 0..4 {
                profile.layers[layer].binding_mut(source).unwrap().target =
                    Target::System { system };
                if layer == index {
                    assert!(profile.validate_for_device(device).is_err());
                } else {
                    assert!(profile.validate_for_device(device).is_ok());
                    let yaml = profile.to_yaml().unwrap();
                    assert_eq!(Profile::parse_for_device(&yaml, device).unwrap(), profile);
                    assert!(yaml.contains(&format!("system: shift{index}")));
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
    let xbox = padnorm_gamepad::models::find("xbox_360").unwrap();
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
    let unknown =
        Profile::parse_for_device(&yaml.replace("gamepad: dpad_up", "xbox: dpad_up"), xbox)
            .unwrap();
    assert_eq!(
        unknown.layers[0]
            .binding(GamepadButton::South)
            .unwrap()
            .target,
        GamepadButton::South.into()
    );
    assert!(!Target::from(GamepadButton::LeftPaddle2).is_supported_by(xbox.default_output));
}

#[test]
fn explicit_output_roundtrips_for_each_input_without_discarding_targets() {
    use padnorm_gamepad::models::DEVICES;

    for input in DEVICES {
        let fallback = Profile::for_device(input);
        let legacy = fallback.to_yaml().unwrap();
        assert!(!legacy.contains("output:"));
        assert_eq!(fallback.output_kind(input), input.default_output);

        for (output, id) in [
            (OutputKind::DualSense, "dualsense"),
            (OutputKind::DualSenseEdge, "dualsense_edge"),
            (OutputKind::Xbox360, "xbox_360"),
            (OutputKind::DualShock4, "dualshock_4"),
            (OutputKind::Switch2Pro, "switch_2_pro"),
        ] {
            let mut profile = fallback.clone();
            profile.output = Some(output);
            profile.layers[0]
                .binding_mut(GamepadButton::South)
                .unwrap()
                .target = GamepadButton::LeftPaddle2.into();

            let yaml = profile.to_yaml().unwrap();
            assert!(yaml.contains(&format!("output: {id}")));
            let loaded = Profile::parse_for_device(&yaml, input).unwrap();
            assert_eq!(loaded, profile);
            assert_eq!(loaded.output_kind(input), output);
            assert_eq!(Profile::repair(&yaml, input).unwrap(), profile);
            assert_eq!(
                Profile::merge_three_way(&fallback, &profile, &fallback),
                profile
            );
        }
        assert!(Profile::parse_for_device(&format!("output: unknown\n{legacy}"), input).is_err());
    }
}

#[test]
fn virtual_target_capability_is_independent_of_physical_buttons() {
    let xbox = padnorm_gamepad::models::find("xbox_360").unwrap();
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
    padnorm_gamepad::models::find("dualsense_edge").unwrap()
}

fn parse(content: &str) -> io::Result<Profile> {
    Profile::parse_for_device(content, device())
}

#[test]
fn device_identity_is_optional_and_does_not_change_compatibility_loading() {
    for source in padnorm_gamepad::models::DEVICES {
        let yaml = Profile::for_device(source).to_yaml().unwrap();
        assert!(yaml.contains(&format!("device: {}\n", source.id)));
        for destination in padnorm_gamepad::models::DEVICES {
            let loaded = Profile::parse_for_device(&yaml, destination).unwrap();
            assert_eq!(loaded, Profile::for_device(destination));
            let legacy = yaml.replace(&format!("device: {}\n", source.id), "");
            let loaded_legacy = Profile::parse_for_device(&legacy, destination).unwrap();
            assert_eq!(loaded_legacy, loaded);
        }
        let future = yaml.replace(
            &format!("device: {}\n", source.id),
            "device: future_device\n",
        );
        let loaded = Profile::parse_for_device(&future, source).unwrap();
        assert_eq!(loaded, Profile::for_device(source));
        let invalid = yaml.replace(&format!("device: {}\n", source.id), "device: [invalid]\n");
        assert!(Profile::parse_for_device(&invalid, source).is_err());
        let duplicate = yaml.replace(
            &format!("device: {}\n", source.id),
            &format!("device: {}\ndevice: xbox_360\n", source.id),
        );
        assert!(Profile::parse_for_device(&duplicate, source).is_err());
    }
}

#[test]
fn yaml_roundtrip_and_invalid_profiles() {
    let profile = Profile::for_device(device());
    let yaml = serde_saphyr::to_string(&profile).unwrap();
    assert_eq!(parse(&yaml).unwrap(), profile);
    assert!(parse("").is_err());
    assert_eq!(parse(&(yaml.clone() + "unknown: true\n")).unwrap(), profile);
    let mut missing = profile.clone();
    missing.layers[0].buttons.remove(&GamepadButton::ALL[0]);
    assert_eq!(
        parse(&serde_saphyr::to_string(&missing).unwrap()).unwrap(),
        profile
    );
    let mut invalid = profile;
    invalid.layers[0]
        .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
        .stick_mut()
        .inner_deadzone = invalid.layers[0]
        .axis(crate::mapping::gamepad::Axis::LeftStick)
        .stick()
        .outer_deadzone;
    assert!(parse(&serde_saphyr::to_string(&invalid).unwrap()).is_err());
    assert!(
        parse(&yaml.replace("  south:", "  south: {target: {gamepad: east}}\n  south:")).is_err()
    );
}

#[test]
fn strict_load_keeps_target_errors_structured_and_repair_skips_invalid_bindings() {
    for (source, expected) in [
        ("false", message::err_mapping_target_syntax()),
        ("{}", message::err_mapping_empty_target()),
        (
            "{gamepad: south, keyboard: n}",
            message::err_mapping_single_target(),
        ),
        (
            "{plugin: {plugin: ' alpha', id: action}}",
            message::err_plugin_invalid_id(&" alpha"),
        ),
        (
            "{plugin: {plugin: alpha, id: ''}}",
            message::err_plugin_invalid_id(&""),
        ),
    ] {
        let yaml = format!(
            "layers:\n  - buttons:\n      south:\n        target: {source}\n  - {{}}\n  - {{}}\n  - {{}}\n"
        );
        let error = parse(&yaml).unwrap_err();
        assert_eq!(crate::integrations::errors::to_text(&error), expected);
        let unrelated_error = parse(&format!("device: [invalid]\n{yaml}")).unwrap_err();
        assert_eq!(
            crate::integrations::errors::to_text(&unrelated_error),
            expected
        );
        assert!(unrelated_error.get_ref().unwrap().source().is_none());
        assert_eq!(
            Profile::repair(&yaml, device()).unwrap(),
            Profile::for_device(device())
        );
    }

    let yaml = "device: [invalid]\nlayers:\n  - {}\n  - {}\n  - {}\n  - {}\n";
    assert!(matches!(
        crate::integrations::errors::to_text(&parse(yaml).unwrap_err()),
        Text::Raw(_)
    ));
}

#[test]
fn strict_load_validates_axis_reference_ids_and_keeps_override_ids() {
    let yaml = "layers:\n  - axes:\n      left_stick: {kind: stick, plugin: {plugin: alpha, id: ''}}\n  - {}\n  - {}\n  - {}\n";
    assert_eq!(
        crate::integrations::errors::to_text(&parse(yaml).unwrap_err()),
        message::err_plugin_invalid_id(&"")
    );
    assert_eq!(
        Profile::repair(yaml, device()).unwrap(),
        Profile::for_device(device())
    );

    let yaml = "layers:\n  - plugin_config:\n      button_south: {target: {plugin: alpha, id: ''}, values: {}}\n  - {}\n  - {}\n  - {}\n";
    let profile = parse(yaml).unwrap();
    assert!(
        profile.layers[0].plugin_config()["button_south"]
            .target
            .id
            .is_empty()
    );
}

#[test]
fn same_device_preserves_extra_sources_and_inactive_targets() {
    let edge = device();
    let standard = padnorm_gamepad::models::find("dualsense").unwrap();
    let profile = Profile::for_device(standard);
    assert_eq!(profile.layers[0].buttons.len(), 18);
    assert!(
        !profile.layers[0]
            .buttons
            .contains_key(&GamepadButton::LeftPaddle2)
    );
    let yaml = serde_saphyr::to_string(&profile).unwrap();
    assert_eq!(Profile::parse_for_device(&yaml, standard).unwrap(), profile);
    assert_eq!(
        Profile::parse_for_device(&yaml, edge).unwrap(),
        Profile::for_device(edge)
    );
    let edge_yaml = serde_saphyr::to_string(&Profile::for_device(edge)).unwrap();
    assert_eq!(
        Profile::parse_for_device(&edge_yaml, standard).unwrap(),
        profile
    );

    for button in [
        GamepadButton::LeftPaddle1,
        GamepadButton::RightPaddle1,
        GamepadButton::LeftPaddle2,
        GamepadButton::RightPaddle2,
    ] {
        let mut inactive = profile.clone();
        inactive.layers[0]
            .binding_mut(GamepadButton::South)
            .unwrap()
            .target = button.into();
        inactive.validate_for_device(standard).unwrap();
        let yaml = inactive.to_yaml().unwrap();
        assert_eq!(
            Profile::parse_for_device(&yaml, standard).unwrap(),
            inactive
        );
        assert_eq!(Profile::repair(&yaml, standard).unwrap(), inactive);

        inactive.identify_device(edge);
        assert!(inactive.validate_for_device(standard).is_err());
        assert_eq!(
            Profile::parse_for_device(&inactive.to_yaml().unwrap(), standard).unwrap(),
            profile
        );
        let mut extra = profile.clone();
        assert_eq!(
            extra.layers[0].source_binding(button.into()),
            Some(ButtonBinding::identity(button))
        );
        extra.layers[0].set_button_binding(
            standard,
            button,
            ButtonBinding::identity(GamepadButton::South),
        );
        extra.validate_for_device(standard).unwrap();
        let yaml = extra.to_yaml().unwrap();
        assert_eq!(Profile::parse_for_device(&yaml, standard).unwrap(), extra);
        assert_eq!(Profile::repair(&yaml, standard).unwrap(), extra);
        extra.layers[0].binding_mut(button).unwrap().target = Target::System {
            system: SystemButton::Shift0,
        };
        assert!(extra.validate_for_device(standard).is_err());
        extra.layers[0].set_button_binding(standard, button, ButtonBinding::identity(button));
        assert_eq!(extra, profile);
    }
}

#[test]
fn cross_device_loading_keeps_known_fields_and_discards_incompatible_ones() {
    let devices = padnorm_gamepad::models::DEVICES;
    let plugin: crate::plugins::ButtonTarget =
        serde_saphyr::from_str("{plugin: missing_plugin, id: action}").unwrap();
    for source in devices {
        let mut original = Profile::for_device(source);
        let target = if source.supports_output_button(GamepadButton::Misc1) {
            GamepadButton::Misc1
        } else {
            GamepadButton::North
        };
        for (index, layer) in original.layers.iter_mut().enumerate() {
            layer.binding_mut(GamepadButton::South).unwrap().target = Target::Plugin {
                plugin: plugin.clone(),
            };
            layer.binding_mut(GamepadButton::East).unwrap().target = Target::Keyboard {
                keyboard: crate::mapping::keyboard::Key::N,
            };
            layer.binding_mut(GamepadButton::West).unwrap().target = target.into();
            layer
                .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
                .stick_mut()
                .inner_deadzone = 10.0 + index as f64;
            layer
                .edit_axis(crate::mapping::gamepad::Axis::RightTrigger)
                .trigger_mut()
                .quick_trigger = true;
            if let Some(touchpad) = layer.touchpad_mut() {
                touchpad.left.touch = Some(ButtonBinding::identity(GamepadButton::Touchpad));
            }
            layer.plugin_config_mut().insert(
                crate::settings::profile::PluginSlot::Button(GamepadButton::South.into()).key(),
                PluginOverride {
                    target: ControlId {
                        plugin: "missing_plugin".into(),
                        id: "action".into(),
                    },
                    values: [("speed".into(), ConfigValue::Slider(42.0))].into(),
                },
            );
        }
        let yaml = original.to_yaml().unwrap();
        for destination in devices {
            let loaded = Profile::parse_for_device(&yaml, destination).unwrap();
            loaded.validate_for_device(destination).unwrap();
            for (index, layer) in loaded.layers.iter().enumerate() {
                assert_eq!(
                    layer.binding(GamepadButton::South).unwrap().target,
                    Target::Plugin {
                        plugin: plugin.clone()
                    }
                );
                assert_eq!(
                    layer.binding(GamepadButton::East),
                    original.layers[index].binding(GamepadButton::East)
                );
                assert_eq!(
                    layer
                        .axis(crate::mapping::gamepad::Axis::LeftStick)
                        .stick()
                        .inner_deadzone,
                    10.0 + index as f64
                );
                assert!(
                    layer
                        .axis(crate::mapping::gamepad::Axis::RightTrigger)
                        .trigger()
                        .quick_trigger
                );
                assert_eq!(
                    layer.plugin_config(),
                    original.layers[index].plugin_config()
                );
                let expected = if destination.supports_output_button(target) {
                    target.into()
                } else {
                    GamepadButton::West.into()
                };
                assert_eq!(layer.binding(GamepadButton::West).unwrap().target, expected);
                assert_eq!(layer.touchpad().is_some(), destination.has_touchpad());
                if source.has_touchpad() && destination.has_touchpad() {
                    assert_eq!(layer.touchpad(), original.layers[index].touchpad());
                }
            }
        }
    }
}

#[test]
fn loading_preserves_unquoted_keyboard_keys_and_yaml_booleans() {
    let device = device();
    let mut profile = Profile::for_device(device);
    profile.layers[0]
        .binding_mut(GamepadButton::South)
        .unwrap()
        .target = Target::Keyboard {
        keyboard: crate::mapping::keyboard::Key::N,
    };
    profile.layers[0]
        .binding_mut(GamepadButton::East)
        .unwrap()
        .target = Target::Keyboard {
        keyboard: crate::mapping::keyboard::Key::Y,
    };
    profile.layers[0]
        .binding_mut(GamepadButton::South)
        .unwrap()
        .turbo = true;
    profile.layers[0]
        .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
        .stick_mut()
        .invert_y = true;
    let touchpad = profile.layers[0].touchpad_mut().unwrap();
    let touch = Some(ButtonBinding::identity(Target::Keyboard {
        keyboard: crate::mapping::keyboard::Key::N,
    }));
    touchpad.left.touch = touch.clone();
    touchpad.whole.touch = touch;
    profile.layers[0].plugin_config_mut().insert(
        crate::settings::profile::PluginSlot::Button(GamepadButton::South.into()).key(),
        PluginOverride {
            target: ControlId {
                plugin: "example".into(),
                id: "action".into(),
            },
            values: [("enabled".into(), ConfigValue::Toggle(true))].into(),
        },
    );
    let yaml = serde_saphyr::to_string(&profile)
        .unwrap()
        .replace("keyboard: 'n'", "keyboard: n")
        .replace("keyboard: 'y'", "keyboard: y")
        .replace("keyboard: \"n\"", "keyboard: n")
        .replace("keyboard: \"y\"", "keyboard: y")
        .replacen("turbo: true", "turbo: yes", 1)
        .replacen("invert_y: true", "invert_y: on", 1)
        .replacen("enabled: true", "enabled: yes", 1);
    assert!(yaml.contains("keyboard: n") && yaml.contains("keyboard: y"));
    assert!(yaml.contains("enabled: yes"));
    assert_eq!(Profile::parse_for_device(&yaml, device).unwrap(), profile);
    assert!(
        Profile::parse_for_device(&yaml.replacen("keyboard: n", "keyboard: false", 1), device)
            .is_err()
    );
}

#[test]
fn loading_discards_unknown_nested_fields_but_rejects_invalid_known_values() {
    let device = device();
    let mut profile = Profile::for_device(device);
    profile.layers[0]
        .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
        .stick_mut()
        .curve_parameters
        .strength = 1.2;
    let yaml = serde_saphyr::to_string(&profile).unwrap();
    let extra = yaml
        .replacen("layers:\n", "unknown_root: true\nlayers:\n", 1)
        .replacen("- buttons:\n", "- unknown_layer: true\n  buttons:\n", 1)
        .replacen("    south:\n", "    unknown_button: {target: {gamepad: future}}\n    south:\n      unknown_binding: true\n", 1)
        .replacen("gamepad: south", "gamepad: south\n        unknown_target: true", 1)
        .replacen("\n    left_stick:\n", "\n    left_stick:\n      unknown_axis: true\n", 1)
        .replacen("      curve_parameters:\n", "      curve_parameters:\n        unknown_curve: true\n", 1)
        .replacen("    left:\n      touch:", "    left:\n      unknown_region: true\n      touch:", 1);
    for marker in [
        "unknown_root",
        "unknown_layer",
        "unknown_button",
        "unknown_binding",
        "unknown_target",
        "unknown_axis",
        "unknown_curve",
        "unknown_region",
    ] {
        assert!(extra.contains(marker), "缺少测试字段 {marker}");
    }
    assert_eq!(parse(&extra).unwrap(), profile);
    assert!(parse(&yaml.replacen("turbo: false", "turbo: wrong", 1)).is_err());
    assert!(parse(&yaml.replacen("gamepad: south", "keyboard: unknown_key", 1)).is_err());
    assert!(
        parse(&yaml.replacen("gamepad: south", "gamepad: south\n        keyboard: n", 1)).is_err()
    );
    assert!(parse(&yaml.replace("inner_deadzone: 0.0", "inner_deadzone: 100.0")).is_err());
    assert_eq!(
        parse("layers: [{}, {}, {}, {}]").unwrap(),
        Profile::for_device(device)
    );
}

#[test]
fn loading_preserves_plugin_id_scalar_strings() {
    let device = device();
    let mut profile = Profile::for_device(device);
    let layer = &mut profile.layers[0];
    let button: crate::plugins::ButtonTarget =
        serde_saphyr::from_str("{plugin: n, id: 1e3}").unwrap();
    let stick: crate::plugins::StickTarget =
        serde_saphyr::from_str("{plugin: 001, id: no}").unwrap();
    let trigger: crate::plugins::TriggerTarget =
        serde_saphyr::from_str("{plugin: yes, id: 0x10}").unwrap();
    layer.binding_mut(GamepadButton::South).unwrap().target = Target::Plugin {
        plugin: button.clone(),
    };
    layer.touchpad_mut().unwrap().left.touch =
        Some(ButtonBinding::identity(Target::Plugin { plugin: button }));
    layer
        .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
        .stick_mut()
        .plugin = Some(stick);
    layer
        .edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
        .trigger_mut()
        .plugin = Some(trigger);
    layer.plugin_config_mut().insert(
        crate::settings::profile::PluginSlot::Button(GamepadButton::South.into()).key(),
        PluginOverride {
            target: ControlId {
                plugin: "n".into(),
                id: "1e3".into(),
            },
            values: [("enabled".into(), ConfigValue::Toggle(true))].into(),
        },
    );
    let yaml = serde_saphyr::to_string(&profile)
        .unwrap()
        .replace("'n'", "n")
        .replace("\"n\"", "n")
        .replace("'1e3'", "1e3")
        .replace("\"1e3\"", "1e3")
        .replace("'001'", "001")
        .replace("\"001\"", "001")
        .replace("'no'", "no")
        .replace("\"no\"", "no")
        .replace("'yes'", "yes")
        .replace("\"yes\"", "yes")
        .replace("'0x10'", "0x10")
        .replace("\"0x10\"", "0x10");
    for field in [
        "plugin: n",
        "id: 1e3",
        "plugin: 001",
        "id: no",
        "plugin: yes",
        "id: 0x10",
    ] {
        assert!(yaml.contains(field), "{field}");
    }
    assert_eq!(parse(&yaml).unwrap(), profile);
    assert!(parse(&yaml.replacen("id: 1e3", "id: null", 1)).is_err());
    assert!(parse(&yaml.replacen("id: 1e3", "id: !!bool true", 1)).is_err());
    let tagged_bool = yaml.replacen("enabled: true", "enabled: !!bool yes", 1);
    assert_eq!(parse(&tagged_bool).unwrap(), profile);
    let alias = yaml
        .replacen("plugin: n", "plugin: &id n", 1)
        .replacen("id: 1e3", "id: &num 1e3", 1)
        .replacen("plugin: n", "plugin: *id", 1)
        .replacen("id: 1e3", "id: *num", 1);
    assert_eq!(parse(&alias).unwrap(), profile);
    let merged = yaml
        .replacen("device:", "shared: &ref {plugin: n, id: 1e3}\ndevice:", 1)
        .replacen("plugin: n\n          id: 1e3", "<<: *ref", 1);
    assert!(merged.contains("<<: *ref"));
    assert_eq!(parse(&merged).unwrap(), profile);
}

#[test]
fn plugin_overrides_use_the_same_guid_as_bindings() {
    for (plugin, expected) in [
        (
            "019B6BAE-8FC4-49C9-AEF2-2E392D022E7E",
            "019b6bae-8fc4-49c9-aef2-2e392d022e7e",
        ),
        ("LegacyPlugin", "LegacyPlugin"),
    ] {
        let yaml = format!(
            "layers:
  - buttons:
      south: {{target: {{plugin: &control {{plugin: {plugin}, id: Action}}}}}}
    plugin_config:
      button_south: {{target: *control, values: {{enabled: true}}}}
  - {{}}
  - {{}}
  - {{}}"
        );
        let profile = parse(&yaml).unwrap();
        assert_eq!(Profile::repair(&yaml, device()).unwrap(), profile);
        let layer = &profile.layers[0];
        let slot = PluginSlot::Button(GamepadButton::South.into());
        let target = &layer.plugin_config()[&slot.key()].target;
        assert_eq!(layer.plugin_target(slot), Some(target));
        assert_eq!(target.plugin, expected);
        assert_eq!(target.id, "Action");
    }
}

#[test]
fn loading_filters_incompatible_plugin_sources_and_target_identifiers() {
    let edge = device();
    let xbox = padnorm_gamepad::models::find("xbox_360").unwrap();
    let plugin: crate::plugins::ButtonTarget =
        serde_saphyr::from_str("{plugin: missing_plugin, id: action}").unwrap();
    let mut profile = Profile::for_device(edge);
    profile.output = Some(OutputKind::Switch2Pro);
    let layer = &mut profile.layers[0];
    layer.binding_mut(GamepadButton::South).unwrap().target = Target::Plugin {
        plugin: plugin.clone(),
    };
    layer.set_button_binding(
        edge,
        GamepadButton::Misc2,
        ButtonBinding::identity(Target::Plugin {
            plugin: plugin.clone(),
        }),
    );
    let entry = PluginOverride {
        target: ControlId {
            plugin: "missing_plugin".into(),
            id: "action".into(),
        },
        values: [("speed".into(), ConfigValue::Slider(42.0))].into(),
    };
    for slot in [
        crate::settings::profile::PluginSlot::Button(GamepadButton::South.into()),
        PluginSlot::Button(GamepadButton::Misc2.into()),
        crate::settings::profile::PluginSlot::Button(GamepadButton::LeftPaddle1.into()),
        PluginSlot::Button(crate::mapping::gamepad::PressSource::Touchpad(
            TouchpadSide::Left,
            TouchpadAction::Touch,
        )),
    ] {
        layer.plugin_config_mut().insert(slot.key(), entry.clone());
    }
    let yaml = serde_saphyr::to_string(&profile)
        .unwrap()
        .replace(
            "\n        plugin: missing_plugin\n",
            "\n        plugin: missing_plugin\n        ignored_id_field: true\n",
        )
        .replace(
            "\n          plugin: missing_plugin\n",
            "\n          plugin: missing_plugin\n          ignored_id_field: true\n",
        );
    assert!(yaml.contains("ignored_id_field"));
    assert_eq!(Profile::parse_for_device(&yaml, edge).unwrap(), profile);
    assert_eq!(Profile::repair(&yaml, edge).unwrap(), profile);
    let loaded = Profile::parse_for_device(&yaml, xbox).unwrap();
    assert!(loaded.layers[0].binding(GamepadButton::Misc2).is_none());
    assert_eq!(
        loaded.layers[0]
            .binding(GamepadButton::South)
            .unwrap()
            .target,
        Target::Plugin { plugin }
    );
    assert_eq!(loaded.layers[0].plugin_config().len(), 1);
    assert_eq!(
        loaded.layers[0].plugin_config()
            [&crate::settings::profile::PluginSlot::Button(GamepadButton::South.into()).key()],
        entry
    );
}

#[test]
fn touchpad_requires_explicit_regions_and_rejects_legacy_sources() {
    for model in [device(), &padnorm_gamepad::models::STANDARD] {
        let mut profile = Profile::for_device(model);
        profile.layers[0].set_button_binding(
            model,
            GamepadButton::Touchpad,
            ButtonBinding::identity(GamepadButton::South),
        );
        profile.validate_for_device(model).unwrap();
        let yaml = profile.to_yaml().unwrap();
        assert_eq!(Profile::parse_for_device(&yaml, model).unwrap(), profile);
        assert_eq!(Profile::repair(&yaml, model).unwrap(), profile);
    }
    let profile = Profile::for_device(device());
    let yaml = serde_saphyr::to_string(&profile).unwrap();
    let legacy_entry =
        "buttons:\n  touchpad:\n    target:\n      gamepad: south\n    toggle: true\n";
    let mixed = yaml.replacen("buttons:\n", legacy_entry, 1);
    assert!(parse(&mixed).is_err());
    let missing = &yaml[..yaml.find("touchpad:\n").unwrap()];
    assert!(parse(missing).is_err());
    let legacy = missing.replacen("buttons:\n", legacy_entry, 1);
    assert!(parse(&legacy).is_err());

    let standard = padnorm_gamepad::models::find("dualsense").unwrap();
    let mut invalid = Profile::for_device(standard);
    invalid.layers[0].touchpad_mut().unwrap().left.touch =
        Some(ButtonBinding::identity(GamepadButton::LeftPaddle2));
    assert_eq!(
        Profile::parse_for_device(&invalid.to_yaml().unwrap(), standard).unwrap(),
        invalid
    );
    invalid.layers[0].touchpad_mut().unwrap().left.touch = Some(ButtonBinding {
        turbo_interval_ms: 1,
        ..ButtonBinding::identity(GamepadButton::South)
    });
    assert!(invalid.validate_for_device(standard).is_err());
}

#[test]
fn touchpad_mode_preserves_existing_bindings_and_explicit_single_slot() {
    let device = device();
    let default = Profile::for_device(device);
    assert!(!default.touchpad_split());
    let legacy_default = default
        .to_yaml()
        .unwrap()
        .replace("touchpad_split: false\n", "");
    assert_eq!(
        Profile::parse_for_device(&legacy_default, device).unwrap(),
        default
    );
    let legacy = "layers:\n  - touchpad:\n      left: {press: {target: {gamepad: south}}}\n      right: {}\n  - {}\n  - {}\n  - {}\n";
    let base = Profile::parse_for_device(legacy, device).unwrap();
    assert!(base.touchpad_split());
    assert_eq!(Profile::repair(legacy, device).unwrap(), base);

    let mut ours = base.clone();
    ours.touchpad_split = Some(false);
    ours.layers[0].touchpad_mut().unwrap().whole.press =
        Some(ButtonBinding::identity(GamepadButton::North));
    let mut theirs = base.clone();
    theirs.layers[0].touchpad_mut().unwrap().right.press =
        Some(ButtonBinding::identity(GamepadButton::East));
    let merged = Profile::merge_three_way(&base, &ours, &theirs);
    assert!(!merged.touchpad_split());
    let mut expected = ours;
    expected.layers[0].touchpad_mut().unwrap().right =
        theirs.layers[0].touchpad().unwrap().right.clone();
    assert_eq!(merged, expected);
    let yaml = merged.to_yaml().unwrap();
    assert!(yaml.contains("touchpad_split: false"));
    assert_eq!(Profile::parse_for_device(&yaml, device).unwrap(), merged);
    assert_eq!(Profile::repair(&yaml, device).unwrap(), merged);

    let xbox = padnorm_gamepad::models::find("xbox_360").unwrap();
    let imported = Profile::parse_for_device(&base.to_yaml().unwrap(), xbox).unwrap();
    assert!(imported.touchpad_split.is_none());
}

/// 固定的外部手动编辑样本（流式映射、注释、未加引号标量），期望 Profile 独立构造，
/// 不经过被测解析器的序列化，用以核对单遍解析与旧三遍实现的兼容性。
#[test]
fn fixed_external_yaml_parses_to_independent_expected_profile() {
    use crate::mapping::keyboard::Key;
    use crate::mapping::mouse::Action;

    let yaml = r#"# 外部手动编辑样本
layers:
  - buttons:
      south: {target: {plugin: {plugin: 001, id: 1e3}}}
      east: {target: {keyboard: n}, turbo: yes}
      west: {target: {keyboard: y}}
    axes:
      left_stick: {kind: stick, invert_y: on, plugin: {plugin: yes, id: no}}
      left_trigger: {kind: trigger, plugin: {plugin: n, id: 0x10}}
    touchpad:
      left: {touch: {target: {keyboard: n}}, press: {target: {gamepad: south}}}
      right: {touch: null, press: {target: {mouse: left}}}
    plugin_config:
      button_south: {target: {plugin: 001, id: 1e3}, values: {speed: 42, enabled: yes}}
  - buttons:
      south: {target: {keyboard: n}}
  - {}
  - {}
"#;

    let device = device();
    let button: crate::plugins::ButtonTarget =
        serde_saphyr::from_str("{plugin: '001', id: '1e3'}").unwrap();
    let stick: crate::plugins::StickTarget =
        serde_saphyr::from_str("{plugin: 'yes', id: 'no'}").unwrap();
    let trigger: crate::plugins::TriggerTarget =
        serde_saphyr::from_str("{plugin: 'n', id: '0x10'}").unwrap();
    let mut expected = Profile::for_device(device);
    expected.touchpad_split = Some(true);
    let layer = &mut expected.layers[0];
    layer.binding_mut(GamepadButton::South).unwrap().target = Target::Plugin { plugin: button };
    let east = layer.binding_mut(GamepadButton::East).unwrap();
    east.target = Target::Keyboard { keyboard: Key::N };
    east.turbo = true;
    layer.binding_mut(GamepadButton::West).unwrap().target = Target::Keyboard { keyboard: Key::Y };
    layer
        .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
        .stick_mut()
        .invert_y = true;
    layer
        .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
        .stick_mut()
        .plugin = Some(stick);
    layer
        .edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
        .trigger_mut()
        .plugin = Some(trigger);
    let touchpad = layer.touchpad_mut().unwrap();
    touchpad.left.touch = Some(ButtonBinding::identity(Target::Keyboard {
        keyboard: Key::N,
    }));
    touchpad.left.press = Some(ButtonBinding::identity(GamepadButton::South));
    touchpad.right.touch = None;
    touchpad.right.press = Some(ButtonBinding::identity(Target::Mouse {
        mouse: Action::Left,
    }));
    layer.plugin_config_mut().insert(
        crate::settings::profile::PluginSlot::Button(GamepadButton::South.into()).key(),
        PluginOverride {
            target: ControlId {
                plugin: "001".into(),
                id: "1e3".into(),
            },
            values: [
                ("speed".into(), ConfigValue::Slider(42.0)),
                ("enabled".into(), ConfigValue::Toggle(true)),
            ]
            .into(),
        },
    );
    expected.layers[1]
        .binding_mut(GamepadButton::South)
        .unwrap()
        .target = Target::Keyboard { keyboard: Key::N };

    assert_eq!(Profile::parse_for_device(yaml, device).unwrap(), expected);
}

/// 显式标签保持原类型：!!str 数字仍是字符串，!!bool 不被恢复成字符串而按类型报错或读取。
#[test]
fn explicit_tags_preserve_type_and_block_string_restore() {
    let device = device();
    let tagged_str = r#"layers:
  - buttons:
      south:
        target: {plugin: {plugin: !!str 123, id: !!str 456}}
  - {}
  - {}
  - {}
"#;
    let expected: crate::plugins::ButtonTarget =
        serde_saphyr::from_str("{plugin: '123', id: '456'}").unwrap();
    assert_eq!(
        Profile::parse_for_device(tagged_str, device)
            .unwrap()
            .layers[0]
            .binding(GamepadButton::South)
            .unwrap()
            .target,
        Target::Plugin { plugin: expected }
    );
    // 显式布尔标签不恢复为字符串：键盘目标与插件 ID 均按原类型校验失败。
    let keyboard_bool = r#"layers:
  - buttons:
      south:
        target: {keyboard: !!bool yes}
  - {}
  - {}
  - {}
"#;
    assert!(Profile::parse_for_device(keyboard_bool, device).is_err());
    let id_bool = r#"layers:
  - buttons:
      south:
        target: {plugin: {plugin: p, id: !!bool true}}
  - {}
  - {}
  - {}
"#;
    assert!(Profile::parse_for_device(id_bool, device).is_err());
    // 配置值上的显式布尔标签仍按布尔读取。
    let value_bool = r#"layers:
  - plugin_config:
      button_south: {target: {plugin: p, id: a}, values: {enabled: !!bool yes}}
  - {}
  - {}
  - {}
"#;
    let profile = Profile::parse_for_device(value_bool, device).unwrap();
    assert_eq!(
        profile.layers[0].plugin_config()
            [&crate::settings::profile::PluginSlot::Button(GamepadButton::South.into()).key()]
            .values["enabled"],
        ConfigValue::Toggle(true)
    );
}

/// 三方字段合并：草稿改过的字段优先，外部其它改动保留，双方改同一字段草稿赢，逐层隔离。
#[test]
fn merge_three_way_prefers_draft_and_preserves_external_changes() {
    let device = device();
    let base = Profile::for_device(device);

    // 外部改 North→West；草稿改 West→North 与 South→East（不同字段），两者都保留。
    let mut theirs = base.clone();
    theirs.layers[0]
        .binding_mut(GamepadButton::North)
        .unwrap()
        .target = GamepadButton::West.into();
    let mut ours = base.clone();
    ours.layers[0]
        .binding_mut(GamepadButton::West)
        .unwrap()
        .target = GamepadButton::North.into();
    ours.layers[0]
        .binding_mut(GamepadButton::South)
        .unwrap()
        .target = GamepadButton::East.into();
    let merged = Profile::merge_three_way(&base, &ours, &theirs);
    let layer = &merged.layers[0];
    assert_eq!(
        layer.binding(GamepadButton::North).unwrap().target,
        GamepadButton::West.into()
    );
    assert_eq!(
        layer.binding(GamepadButton::West).unwrap().target,
        GamepadButton::North.into()
    );
    assert_eq!(
        layer.binding(GamepadButton::South).unwrap().target,
        GamepadButton::East.into()
    );
    // 草稿与外部都只动 0 层，其它层保持基线。
    assert_eq!(merged.layers[1], base.layers[1]);
    merged.validate_for_device(device).unwrap();

    // 双方改同一字段：草稿赢。
    let mut theirs = base.clone();
    theirs.layers[0]
        .binding_mut(GamepadButton::South)
        .unwrap()
        .target = GamepadButton::West.into();
    let mut ours = base.clone();
    ours.layers[0]
        .binding_mut(GamepadButton::South)
        .unwrap()
        .target = GamepadButton::East.into();
    let merged = Profile::merge_three_way(&base, &ours, &theirs);
    assert_eq!(
        merged.layers[0]
            .binding(GamepadButton::South)
            .unwrap()
            .target,
        GamepadButton::East.into()
    );

    // 外部将同一个目标换成另一协议时，草稿覆盖整个目标，其他外部编辑仍保留。
    let south = theirs.layers[0].binding_mut(GamepadButton::South).unwrap();
    south.target = serde_saphyr::from_str("{keyboard: w}").unwrap();
    south.turbo = true;
    theirs.layers[0]
        .binding_mut(GamepadButton::North)
        .unwrap()
        .target = GamepadButton::West.into();
    let merged = Profile::merge_three_way(&base, &ours, &theirs);
    let layer = &merged.layers[0];
    assert_eq!(
        layer.binding(GamepadButton::South).unwrap().target,
        GamepadButton::East.into()
    );
    assert!(layer.binding(GamepadButton::South).unwrap().turbo);
    assert_eq!(
        layer.binding(GamepadButton::North).unwrap().target,
        GamepadButton::West.into()
    );

    // 嵌套轴字段：草稿未动的左摇杆保留外部值，草稿改过的右摇杆用草稿值。
    let mut theirs = base.clone();
    theirs.layers[0]
        .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
        .stick_mut()
        .inner_deadzone = 10.0;
    let mut ours = base.clone();
    ours.layers[0]
        .edit_axis(crate::mapping::gamepad::Axis::RightStick)
        .stick_mut()
        .inner_deadzone = 20.0;
    let merged = Profile::merge_three_way(&base, &ours, &theirs);
    assert_eq!(
        merged.layers[0]
            .axis(crate::mapping::gamepad::Axis::LeftStick)
            .stick()
            .inner_deadzone,
        10.0
    );
    assert_eq!(
        merged.layers[0]
            .axis(crate::mapping::gamepad::Axis::RightStick)
            .stick()
            .inner_deadzone,
        20.0
    );

    // 基线为空时，草稿和磁盘分别新增不同条目。
    let mut ours = base.clone();
    ours.layers[0].plugin_config_mut().insert(
        crate::settings::profile::PluginSlot::Button(GamepadButton::South.into()).key(),
        PluginOverride {
            target: ControlId {
                plugin: "p".into(),
                id: "a".into(),
            },
            values: [("enabled".into(), ConfigValue::Toggle(true))].into(),
        },
    );
    let mut theirs = base.clone();
    theirs.layers[0].plugin_config_mut().insert(
        crate::settings::profile::PluginSlot::Button(GamepadButton::East.into()).key(),
        PluginOverride {
            target: ControlId {
                plugin: "p".into(),
                id: "b".into(),
            },
            values: [("enabled".into(), ConfigValue::Toggle(false))].into(),
        },
    );
    let merged = Profile::merge_three_way(&base, &ours, &theirs);
    let mut expected = ours.layers[0].plugin_config().clone();
    expected.extend(theirs.layers[0].plugin_config().clone());
    assert_eq!(merged.layers[0].plugin_config(), &expected);

    // 草稿删掉最后一个旧条目时，磁盘新增的另一个条目仍保留。
    let removed = Profile::merge_three_way(&ours, &base, &merged);
    assert_eq!(
        removed.layers[0].plugin_config(),
        theirs.layers[0].plugin_config()
    );
}

#[test]
fn merge_three_way_preserves_independent_curve_edits() {
    use crate::mapping::gamepad::controls::axes::Curve;

    // 旧配置未写曲线参数，加载时应补齐默认值。
    let base = parse("layers: [{}, {}, {}, {}]").unwrap();
    let mut draft = base.clone();
    let layer = &mut draft.layers[0];
    layer
        .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
        .stick_mut()
        .curve_parameters
        .strength = 1.5;
    layer
        .edit_axis(crate::mapping::gamepad::Axis::RightTrigger)
        .trigger_mut()
        .curve_parameters
        .strength = 2.0;

    let mut disk = base.clone();
    let stick = disk.layers[0]
        .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
        .stick_mut();
    stick.curve = Curve::Custom;
    stick.curve_parameters.set_point(0, [None, Some(75.0)], 1.0);
    let trigger = disk.layers[0]
        .edit_axis(crate::mapping::gamepad::Axis::RightTrigger)
        .trigger_mut();
    trigger.curve = Curve::Custom;
    trigger
        .curve_parameters
        .set_point(0, [None, Some(25.0)], 1.0);

    let merged = Profile::merge_three_way(&base, &draft, &disk);
    let mut expected = disk.clone();
    let layer = &mut expected.layers[0];
    layer
        .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
        .stick_mut()
        .curve_parameters
        .strength = 1.5;
    layer
        .edit_axis(crate::mapping::gamepad::Axis::RightTrigger)
        .trigger_mut()
        .curve_parameters
        .strength = 2.0;
    assert_eq!(merged, expected);

    // 草稿把强度恢复默认时，也应保留磁盘上的自定义曲线和控制点。
    assert_eq!(Profile::merge_three_way(&draft, &base, &merged), disk);

    // 控制点没有可持久化的身份，两边编辑时整组取草稿，强度仍可独立合并。
    let mut draft = disk.clone();
    draft.layers[0]
        .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
        .stick_mut()
        .curve_parameters
        .set_point(0, [Some(30.0), None], 1.0);
    let mut external = disk.clone();
    let curve = &mut external.layers[0]
        .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
        .stick_mut()
        .curve_parameters;
    curve.set_point(0, [None, Some(65.0)], 1.0);
    curve.strength = 2.0;
    let merged = Profile::merge_three_way(&disk, &draft, &external);
    let curve = &merged.layers[0]
        .axis(crate::mapping::gamepad::Axis::LeftStick)
        .stick()
        .curve_parameters;
    assert_eq!(curve.points(), &[[30.0, 75.0]]);
    assert_eq!(curve.strength, 2.0);
}

#[test]
fn merge_three_way_resolves_constrained_button_and_axis_fields() {
    let device = device();
    let mut base = Profile::for_device(device);
    base.layers[0].touchpad_mut().unwrap().left.touch =
        Some(ButtonBinding::identity(GamepadButton::South));
    let mut draft = base.clone();
    let mut disk = base.clone();
    let shift = Target::System {
        system: SystemButton::Shift1,
    };
    let ours = &mut draft.layers[0];
    let theirs = &mut disk.layers[0];

    ours.binding_mut(GamepadButton::South).unwrap().target = shift.clone();
    ours.binding_mut(GamepadButton::West)
        .unwrap()
        .turbo_interval_ms = 20;
    ours.binding_mut(GamepadButton::East)
        .unwrap()
        .turbo_jitter_ms = 50;
    ours.touchpad_mut()
        .unwrap()
        .left
        .touch
        .as_mut()
        .unwrap()
        .target = shift;
    ours.edit_axis(crate::mapping::gamepad::Axis::LeftStick)
        .stick_mut()
        .inner_deadzone = 70.0;
    ours.edit_axis(crate::mapping::gamepad::Axis::RightStick)
        .stick_mut()
        .inner_deadzone = 10.0;
    ours.edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
        .trigger_mut()
        .outer_deadzone = 40.0;

    theirs.binding_mut(GamepadButton::South).unwrap().turbo = true;
    theirs
        .binding_mut(GamepadButton::West)
        .unwrap()
        .turbo_jitter_ms = 50;
    theirs
        .binding_mut(GamepadButton::East)
        .unwrap()
        .turbo_interval_ms = 20;
    theirs.binding_mut(GamepadButton::North).unwrap().toggle = true;
    theirs
        .touchpad_mut()
        .unwrap()
        .left
        .touch
        .as_mut()
        .unwrap()
        .turbo = true;
    theirs
        .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
        .stick_mut()
        .outer_deadzone = 50.0;
    theirs
        .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
        .stick_mut()
        .invert_y = true;
    theirs
        .edit_axis(crate::mapping::gamepad::Axis::RightStick)
        .stick_mut()
        .outer_deadzone = 90.0;
    theirs
        .edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
        .trigger_mut()
        .inner_deadzone = 60.0;
    theirs
        .edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
        .trigger_mut()
        .quick_trigger = true;

    draft.validate_for_device(device).unwrap();
    disk.validate_for_device(device).unwrap();
    let merged = Profile::merge_three_way(&base, &draft, &disk);
    merged.validate_for_device(device).unwrap();
    let merged = &merged.layers[0];
    let ours = &draft.layers[0];
    for button in [
        GamepadButton::South,
        GamepadButton::West,
        GamepadButton::East,
    ] {
        assert_eq!(merged.binding(button), ours.binding(button));
    }
    assert!(merged.binding(GamepadButton::North).unwrap().toggle);
    assert_eq!(merged.touchpad(), ours.touchpad());
    let stick = merged
        .axis(crate::mapping::gamepad::Axis::LeftStick)
        .stick();
    assert_eq!((stick.inner_deadzone, stick.outer_deadzone), (70.0, 100.0));
    assert!(stick.invert_y);
    let stick = merged
        .axis(crate::mapping::gamepad::Axis::RightStick)
        .stick();
    assert_eq!((stick.inner_deadzone, stick.outer_deadzone), (10.0, 90.0));
    let trigger = merged
        .axis(crate::mapping::gamepad::Axis::LeftTrigger)
        .trigger();
    assert_eq!(
        (trigger.inner_deadzone, trigger.outer_deadzone),
        (0.0, 40.0)
    );
    assert!(trigger.quick_trigger);
}

#[test]
fn merge_three_way_resolves_shared_axis_targets_with_their_plugin_values() {
    let device = device();
    let target = |id: &str| ControlId {
        plugin: "alpha".into(),
        id: id.into(),
    };
    let initial = |id: &str| PluginOverride {
        target: target(id),
        values: [("enabled".into(), ConfigValue::Toggle(true))].into(),
    };
    let mut base = Profile::for_device(device);
    let layer = &mut base.layers[0];
    layer
        .edit_axis(crate::mapping::gamepad::Axis::RightStick)
        .stick_mut()
        .plugin = Some(serde_saphyr::from_str("{plugin: alpha, id: old_stick}").unwrap());
    layer
        .edit_axis(crate::mapping::gamepad::Axis::RightTrigger)
        .trigger_mut()
        .plugin = Some(serde_saphyr::from_str("{plugin: alpha, id: old_trigger}").unwrap());
    layer
        .plugin_config_mut()
        .insert("right_stick".into(), initial("old_stick"));
    layer
        .plugin_config_mut()
        .insert("right_trigger".into(), initial("old_trigger"));
    let mut draft = base.clone();
    let mut disk = base.clone();
    let ours = &mut draft.layers[0];
    let theirs = &mut disk.layers[0];
    ours.edit_axis(crate::mapping::gamepad::Axis::LeftStick)
        .stick_mut()
        .plugin = Some(serde_saphyr::from_str("{plugin: alpha, id: new_stick}").unwrap());
    ours.edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
        .trigger_mut()
        .plugin = Some(serde_saphyr::from_str("{plugin: alpha, id: new_trigger}").unwrap());
    theirs
        .edit_axis(crate::mapping::gamepad::Axis::RightStick)
        .stick_mut()
        .plugin = ours
        .axis(crate::mapping::gamepad::Axis::LeftStick)
        .stick()
        .plugin
        .clone();
    theirs
        .edit_axis(crate::mapping::gamepad::Axis::RightTrigger)
        .trigger_mut()
        .plugin = ours
        .axis(crate::mapping::gamepad::Axis::LeftTrigger)
        .trigger()
        .plugin
        .clone();
    theirs
        .edit_axis(crate::mapping::gamepad::Axis::RightStick)
        .stick_mut()
        .sensitivity = 1.5;
    theirs
        .edit_axis(crate::mapping::gamepad::Axis::RightTrigger)
        .trigger_mut()
        .quick_trigger = true;
    theirs
        .plugin_config_mut()
        .insert("right_stick".into(), initial("new_stick"));
    theirs
        .plugin_config_mut()
        .insert("right_trigger".into(), initial("new_trigger"));
    theirs
        .plugin_config_mut()
        .insert("button_north".into(), initial("button"));

    draft.validate_for_device(device).unwrap();
    disk.validate_for_device(device).unwrap();
    let merged = Profile::merge_three_way(&base, &draft, &disk);
    merged.validate_for_device(device).unwrap();
    let merged = &merged.layers[0];
    let ours = &draft.layers[0];
    let theirs = &disk.layers[0];
    assert_eq!(
        merged
            .axis(crate::mapping::gamepad::Axis::LeftStick)
            .stick()
            .plugin,
        ours.axis(crate::mapping::gamepad::Axis::LeftStick)
            .stick()
            .plugin
    );
    assert_eq!(
        merged
            .axis(crate::mapping::gamepad::Axis::RightStick)
            .stick()
            .plugin,
        ours.axis(crate::mapping::gamepad::Axis::RightStick)
            .stick()
            .plugin
    );
    assert_eq!(
        merged
            .axis(crate::mapping::gamepad::Axis::LeftTrigger)
            .trigger()
            .plugin,
        ours.axis(crate::mapping::gamepad::Axis::LeftTrigger)
            .trigger()
            .plugin
    );
    assert_eq!(
        merged
            .axis(crate::mapping::gamepad::Axis::RightTrigger)
            .trigger()
            .plugin,
        ours.axis(crate::mapping::gamepad::Axis::RightTrigger)
            .trigger()
            .plugin
    );
    assert_eq!(
        merged
            .axis(crate::mapping::gamepad::Axis::RightStick)
            .stick()
            .sensitivity,
        1.5
    );
    assert!(
        merged
            .axis(crate::mapping::gamepad::Axis::RightTrigger)
            .trigger()
            .quick_trigger
    );
    for slot in ["right_stick", "right_trigger"] {
        assert_eq!(merged.plugin_config()[slot], ours.plugin_config()[slot]);
    }
    assert_eq!(
        merged.plugin_config()["button_north"],
        theirs.plugin_config()["button_north"]
    );
}

#[test]
fn merge_three_way_preserves_plugin_override_links_and_values() {
    merge_keeps_complete_plugin_references();
    merge_preserves_independent_values_for_same_plugin_target();
    merge_treats_missing_and_empty_plugin_overrides_as_field_deletions();
}

fn merge_keeps_complete_plugin_references() {
    let configured = |plugin, stick, trigger| {
        parse(&format!(
            "
layers:
  - axes:
      left_stick:
        kind: stick
        plugin: {{plugin: {plugin}, id: {stick}}}
      right_trigger:
        kind: trigger
        plugin: {{plugin: {plugin}, id: {trigger}}}
    plugin_config:
      left_stick:
        target: {{plugin: {plugin}, id: {stick}}}
        values: {{enabled: true}}
  - {{}}
  - {{}}
  - {{}}
"
        ))
        .unwrap()
    };
    let base = configured("alpha", "stick1", "trigger1");
    let mut draft = configured("alpha", "stick2", "trigger2");
    let mut disk = configured("beta", "stick1", "trigger1");
    disk.layers[0]
        .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
        .stick_mut()
        .inner_deadzone = 10.0;
    disk.layers[0]
        .edit_axis(crate::mapping::gamepad::Axis::RightTrigger)
        .trigger_mut()
        .quick_trigger = true;
    disk.layers[0]
        .plugin_config_mut()
        .get_mut("left_stick")
        .unwrap()
        .values
        .insert("foreign".into(), ConfigValue::Slider(1.0));
    draft.layers[0]
        .plugin_config_mut()
        .get_mut("left_stick")
        .unwrap()
        .values
        .insert("enabled".into(), ConfigValue::Toggle(false));

    let merged = Profile::merge_three_way(&base, &draft, &disk);
    let layer = &merged.layers[0];
    assert_eq!(
        layer
            .axis(crate::mapping::gamepad::Axis::LeftStick)
            .stick()
            .plugin,
        draft.layers[0]
            .axis(crate::mapping::gamepad::Axis::LeftStick)
            .stick()
            .plugin
    );
    assert_eq!(
        layer
            .axis(crate::mapping::gamepad::Axis::RightTrigger)
            .trigger()
            .plugin,
        draft.layers[0]
            .axis(crate::mapping::gamepad::Axis::RightTrigger)
            .trigger()
            .plugin
    );
    assert_eq!(
        layer
            .axis(crate::mapping::gamepad::Axis::LeftStick)
            .stick()
            .inner_deadzone,
        10.0
    );
    assert!(
        layer
            .axis(crate::mapping::gamepad::Axis::RightTrigger)
            .trigger()
            .quick_trigger
    );
    assert_eq!(layer.plugin_config(), draft.layers[0].plugin_config());
    merged.validate_for_device(device()).unwrap();
}

fn merge_preserves_independent_values_for_same_plugin_target() {
    use padnorm_plugin_api::Button;
    use padnorm_plugin_api::Control;

    let base = Profile::for_device(device());
    let target = ControlId {
        plugin: "alpha".into(),
        id: "stick1".into(),
    };
    let with_value = |key: &str, value| {
        let mut profile = base.clone();
        profile.layers[0].plugin_config_mut().insert(
            "left_stick".into(),
            PluginOverride {
                target: target.clone(),
                values: [(key.into(), value)].into(),
            },
        );
        profile
    };
    let draft = with_value(
        "source",
        ConfigValue::Button(Some(Control::Button(Button::South))),
    );
    let disk = with_value("enabled", ConfigValue::Toggle(true));
    let merged = Profile::merge_three_way(&base, &draft, &disk);
    let values = &merged.layers[0].plugin_config()["left_stick"].values;
    assert_eq!(values.len(), 2);
    assert_eq!(values["enabled"], ConfigValue::Toggle(true));
    assert_eq!(
        values["source"],
        draft.layers[0].plugin_config()["left_stick"].values["source"]
    );

    let draft_source =
        ConfigValue::Button(Some(Control::Axis(padnorm_plugin_api::Axis::LeftStick)));
    let disk_source =
        ConfigValue::Button(Some(Control::Axis(padnorm_plugin_api::Axis::RightTrigger)));
    let draft = with_value("source", draft_source.clone());
    let disk = with_value("source", disk_source);
    let merged = Profile::merge_three_way(
        &with_value(
            "source",
            ConfigValue::Button(Some(Control::Button(Button::South))),
        ),
        &draft,
        &disk,
    );
    assert_eq!(
        merged.layers[0].plugin_config()["left_stick"].values["source"],
        draft_source
    );
}

fn merge_treats_missing_and_empty_plugin_overrides_as_field_deletions() {
    let reference = "{plugin: alpha, id: action}";
    let button = Target::Plugin {
        plugin: serde_saphyr::from_str(reference).unwrap(),
    };
    let mut base = Profile::for_device(device());
    let layer = &mut base.layers[0];
    layer.binding_mut(GamepadButton::South).unwrap().target = button.clone();
    layer.touchpad_mut().unwrap().left.touch = Some(ButtonBinding::identity(button));
    layer
        .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
        .stick_mut()
        .plugin = Some(serde_saphyr::from_str(reference).unwrap());
    layer
        .edit_axis(crate::mapping::gamepad::Axis::RightTrigger)
        .trigger_mut()
        .plugin = Some(serde_saphyr::from_str(reference).unwrap());
    let slots = [
        crate::settings::profile::PluginSlot::Button(GamepadButton::South.into()),
        PluginSlot::Button(crate::mapping::gamepad::PressSource::Touchpad(
            TouchpadSide::Left,
            TouchpadAction::Touch,
        )),
        PluginSlot::Axis(crate::mapping::gamepad::Axis::LeftStick),
        PluginSlot::Axis(crate::mapping::gamepad::Axis::RightTrigger),
    ];
    for slot in slots {
        layer.plugin_config_mut().insert(
            slot.key(),
            PluginOverride {
                target: ControlId {
                    plugin: "alpha".into(),
                    id: "action".into(),
                },
                values: [("x".into(), ConfigValue::Slider(2.0))].into(),
            },
        );
    }
    let mut added = base.clone();
    for entry in added.layers[0].plugin_config_mut().values_mut() {
        entry.values.insert("y".into(), ConfigValue::Slider(3.0));
    }

    for omit_slot in [false, true] {
        let mut cleared = base.clone();
        let config = cleared.layers[0].plugin_config_mut();
        if omit_slot {
            config.clear();
        } else {
            for entry in config.values_mut() {
                entry.values.clear();
            }
        }
        for (draft, disk) in [(&cleared, &added), (&added, &cleared)] {
            let merged = Profile::merge_three_way(&base, draft, disk);
            for slot in slots {
                assert_eq!(
                    merged.layers[0].plugin_config()[&slot.key()].values,
                    [("y".into(), ConfigValue::Slider(3.0))].into()
                );
            }
            assert_eq!(parse(&merged.to_yaml().unwrap()).unwrap(), merged);
        }
        assert!(
            Profile::merge_three_way(&base, &cleared, &base).layers[0]
                .plugin_config()
                .is_empty()
        );
    }
}

/// 与 settings 一视同仁：损坏但部分可识别的 profile 抢救保留有效字段，非法字段退默认；
/// 彻底乱码抢救失败。
#[test]
fn repair_salvages_recognizable_fields_and_defaults_the_rest() {
    repair_salvages_fields_and_defaults_invalid_values();
    repair_recovers_unquoted_yaml_scalars();
}

fn repair_salvages_fields_and_defaults_invalid_values() {
    let device = device();
    let mut profile = Profile::for_device(device);
    profile.layers[0]
        .binding_mut(GamepadButton::South)
        .unwrap()
        .target = Target::Keyboard {
        keyboard: crate::mapping::keyboard::Key::N,
    };
    let yaml = profile.to_yaml().unwrap();
    // 注入非法轴值（内死区>=外死区）使严格解析失败，但 South 绑定仍可识别。
    let corrupt = yaml.replacen("inner_deadzone: 0.0", "inner_deadzone: 100.0", 1);
    assert!(Profile::parse_for_device(&corrupt, device).is_err());
    let repaired = Profile::repair(&corrupt, device).unwrap();
    assert_eq!(
        repaired.layers[0]
            .binding(GamepadButton::South)
            .unwrap()
            .target,
        Target::Keyboard {
            keyboard: crate::mapping::keyboard::Key::N
        }
    );
    // 非法左摇杆被跳过，回退默认内死区。
    assert_eq!(
        repaired.layers[0]
            .axis(crate::mapping::gamepad::Axis::LeftStick)
            .stick()
            .inner_deadzone,
        0.0
    );
    // 彻底乱码：松散解析也失败，抢救不出。
    assert!(Profile::repair("buttons: [", device).is_err());
}

/// 抢救复用 parse_for_device 的标量恢复：手改常见的无引号 keyboard: n、turbo: yes
/// 不被整条打回默认（即便同文件含非法轴值使严格解析失败）。
fn repair_recovers_unquoted_yaml_scalars() {
    let device = device();
    let yaml = "layers:\n  - buttons:\n      south:\n        target: {keyboard: n}\n        turbo: yes\n    axes:\n      left_stick: {kind: stick, inner_deadzone: 100.0}\n  - {}\n  - {}\n  - {}\n";
    assert!(Profile::parse_for_device(yaml, device).is_err());
    let repaired = Profile::repair(yaml, device).unwrap();
    let south = repaired.layers[0].binding(GamepadButton::South).unwrap();
    assert_eq!(
        south.target,
        Target::Keyboard {
            keyboard: crate::mapping::keyboard::Key::N
        }
    );
    assert!(south.turbo);
    assert_eq!(
        repaired.layers[0]
            .axis(crate::mapping::gamepad::Axis::LeftStick)
            .stick()
            .inner_deadzone,
        0.0
    );
}
