#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use std::collections::BTreeMap;

use super::*;
use crate::mapping::StickConfig;
use crate::settings::profile::PluginSlot;

fn set_button(input: &mut RawInput, button: GamepadButton, value: u8) {
    input.set_control(
        button,
        ButtonState {
            pressed: value > padnorm_gamepad::models::DEFAULT_TRIGGER_THRESHOLD,
            value,
        },
    );
}

fn set_contacts(input: &mut RawInput, positions: impl IntoIterator<Item = [f32; 2]>) {
    let pad = &mut input.touchpads.first;
    pad.capability = padnorm_gamepad::models::PLAYSTATION_TOUCHPADS[0];
    let mut positions = positions.into_iter();
    pad.update(std::array::from_fn(|slot| {
        positions
            .next()
            .map(|[x, y]| padnorm_plugin_api::TouchpadContact {
                id: slot as u32,
                x,
                y,
                pressure: 1.0,
            })
    }));
}

#[test]
fn remapped_directions_and_motion_are_independent_of_output_kind() {
    use GamepadButton::*;
    use padnorm_gamepad::models::DEVICES;
    use padnorm_gamepad::models::OutputKind;
    let mut input = RawInput::default();
    input.gyro = Some([1.0, 2.0, 3.0]);
    input.accel = Some([0.0, 9.8, 0.0]);
    let directions = [DpadUp, DpadDown, DpadLeft, DpadRight];
    let mut profile = Profile::default();
    for (button, direction) in [South, North, West, East].into_iter().zip(directions) {
        set_button(&mut input, button, 255);
        profile.layers[0].binding_mut(button).unwrap().target = direction.into();
    }
    for kind in OutputKind::ALL {
        profile.output = Some(kind);
        #[cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]
        let (mut endpoint, _, _) =
            padnorm_viiper::Endpoint::loopback(padnorm_viiper::UsbOutput::Gamepad(kind)).unwrap();
        for device in DEVICES {
            let mut physical = input;
            let capabilities = device.input_capabilities();
            for id in capabilities.touchpads() {
                let pad = &mut physical.touchpads[id];
                pad.capability = capabilities.touchpad(id);
                pad.update(std::array::from_fn(|slot| {
                    (slot < usize::from(pad.capability.fingers)).then_some(
                        padnorm_plugin_api::TouchpadContact {
                            id: slot as u32,
                            x: 0.1,
                            y: 0.2,
                            pressure: 1.0,
                        },
                    )
                }));
            }
            let mut mapper = Mapper::new(profile.clone(), capabilities, Default::default());
            let output = mapper.apply(physical, &[]);
            assert!(
                directions
                    .iter()
                    .all(|&button| output.button(button).pressed),
                "{} {kind:?}",
                device.id
            );
            for id in capabilities.touchpads() {
                assert_eq!(output.touchpads[id], Some(physical.touchpads[id].contacts));
            }
            assert_eq!(Some(output.gyro), physical.gyro);
            assert_eq!(Some(output.accel), physical.accel);
            assert!(mapper.remix(&[]) == output);
            #[cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]
            {
                assert_eq!(
                    padnorm_viiper::UsbOutput::Gamepad(profile.output_kind(device)),
                    endpoint.kind()
                );
                endpoint
                    .submit(padnorm_viiper::Frame::Gamepad(&output))
                    .unwrap();
            }
        }
    }
}

fn face_buttons(pressed: u8) -> RawInput {
    use GamepadButton::East;
    use GamepadButton::South;
    use GamepadButton::West;
    let mut input = RawInput::default();
    for (index, button) in [South, East, West].into_iter().enumerate() {
        set_button(
            &mut input,
            button,
            u8::from(pressed & (1 << index) != 0) * 255,
        );
    }
    input
}

#[test]
fn remaps_use_physical_sources_and_merge_simultaneous_targets() {
    use GamepadButton::East;
    use GamepadButton::LeftTrigger;
    use GamepadButton::RightTrigger;
    use GamepadButton::South;
    use GamepadButton::West;
    let device = padnorm_gamepad::models::DEVICES[0];
    let mut profile = Profile::default();
    for (source, gamepad) in [
        (South, East),
        (East, South),
        (West, East),
        (LeftTrigger, RightTrigger),
        (RightTrigger, LeftTrigger),
    ] {
        profile.layers[0].binding_mut(source).unwrap().target = Target::Gamepad { gamepad };
    }
    let mut mapper = Mapper::new(
        profile.clone(),
        device.input_capabilities(),
        Default::default(),
    );
    for (held, south, east) in [
        (1, false, true),
        (7, true, true),
        (4, false, true),
        (0, false, false),
    ] {
        let output = mapper.apply(face_buttons(held), &[]);
        assert_eq!(output.button(South).pressed, south);
        assert_eq!(output.button(East).pressed, east);
        assert!(!output.button(West).pressed);
    }
    let mut input = face_buttons(1);
    set_button(&mut input, LeftTrigger, 7);
    set_button(&mut input, RightTrigger, 190);
    let output = mapper.apply(input, &[]);
    assert_eq!(
        output.button(LeftTrigger),
        ButtonState {
            value: 190,
            pressed: true
        }
    );
    assert_eq!(
        output.button(RightTrigger),
        ButtonState {
            value: 7,
            pressed: false
        }
    );
    profile.layers[0].binding_mut(South).unwrap().target = Target::Gamepad {
        gamepad: LeftTrigger,
    };
    mapper.replace(profile);
    assert_eq!(mapper.apply(input, &[]).button(LeftTrigger).value, 255);
    set_button(&mut input, South, 0);
    assert_eq!(mapper.apply(input, &[]).button(LeftTrigger).value, 190);
}

#[cfg(all(padnorm_desktop, not(padnorm_uinput)))]
#[test]
fn usb_inputs_follow_available_layers_and_wheel_edges() {
    use crate::mapping::KeyboardKey;
    use crate::mapping::MouseAction;
    let mut profile = Profile::default();
    profile.layers[2]
        .binding_mut(GamepadButton::South)
        .unwrap()
        .target = Target::Keyboard {
        keyboard: KeyboardKey::ShiftRight,
    };
    profile.layers[0]
        .binding_mut(GamepadButton::East)
        .unwrap()
        .target = Target::Mouse {
        mouse: MouseAction::WheelLeft,
    };
    let caps = padnorm_gamepad::models::DUALSENSE.input_capabilities();
    let mut mapper = Mapper::new(profile, caps, Default::default());
    assert_eq!(mapper.input_devices, (true, true));
    let mut raw = RawInput::default();
    set_button(&mut raw, GamepadButton::East, 255);
    mapper.apply(raw, &[]);
    let mouse = mapper.mouse_state();
    assert_eq!(mouse.report(Default::default()).pan, -1);
    assert_eq!(mouse.report(mouse).pan, 0);
    mapper.set_input_capabilities(InputCapabilities::new([GamepadButton::East], [], &[]));
    assert_eq!(mapper.input_devices, (false, true));
    mapper.replace(Profile::default());
    assert_eq!(mapper.input_devices, (false, false));
}

#[test]
fn unrelated_profile_edits_do_not_replay_held_inputs() {
    use GamepadButton::*;

    use crate::mapping::KeyboardKey;
    use crate::mapping::MouseAction;
    let mut profile = Profile::default();
    let layer = &mut profile.layers[0];
    layer.binding_mut(South).unwrap().target = Target::Keyboard {
        keyboard: KeyboardKey::N,
    };
    layer.binding_mut(East).unwrap().target = Target::Mouse {
        mouse: MouseAction::WheelUp,
    };
    layer.binding_mut(West).unwrap().target = Target::Mouse {
        mouse: MouseAction::Left,
    };
    let caps = padnorm_gamepad::models::DUALSENSE.input_capabilities();
    let mut mapper = Mapper::new(profile.clone(), caps, Default::default());
    mapper.apply(face_buttons(7), &[]);
    let held = (mapper.keyboard_state(), mapper.mouse_state());
    assert!(held.0.pressed(KeyboardKey::N));
    assert!(held.1.pressed(MouseAction::WheelUp) && held.1.pressed(MouseAction::Left));
    for index in [2, 0] {
        profile.layers[index].binding_mut(North).unwrap().target = East.into();
        mapper.replace(profile.clone());
        assert_eq!((mapper.keyboard_state(), mapper.mouse_state()), held);
        mapper.reapply(&[]);
        assert_eq!((mapper.keyboard_state(), mapper.mouse_state()), held);
        #[cfg(all(padnorm_desktop, not(padnorm_uinput)))]
        assert_eq!(mapper.mouse_state().report(held.1).wheel, 0);
    }
    mapper.replace(Profile::default());
    mapper.reapply(&[]);
    assert_eq!(
        (mapper.keyboard_state(), mapper.mouse_state()),
        Default::default()
    );
}

#[test]
fn toggle_and_turbo_follow_edges_and_reload_for_all_output_types() {
    use GamepadButton::East;
    use GamepadButton::South;

    use crate::mapping::keyboard::Key;
    use crate::mapping::mouse::Action;
    let device = padnorm_gamepad::models::DEVICES[0];
    for target in [
        Target::Gamepad { gamepad: East },
        Target::Keyboard { keyboard: Key::N },
        Target::Mouse {
            mouse: Action::Left,
        },
    ] {
        let mut profile = Profile::default();
        let binding = profile.layers[0].binding_mut(South).unwrap();
        binding.target = target.clone();
        binding.turbo = true;
        binding.toggle = true;
        let mut mapper = Mapper::new(
            profile.clone(),
            device.input_capabilities(),
            Default::default(),
        );
        for (time, held, expected) in [
            (0, 1, true),
            (49, 1, true),
            (50, 1, false),
            (100, 1, true),
            (110, 0, true),
            (150, 0, false),
            (200, 1, false),
            (210, 0, false),
            (220, 1, true),
            (230, 1, true),
            (240, 1, false),
        ] {
            if time == 230 {
                mapper.replace(profile.clone());
            }
            if time == 240 {
                profile.layers[0].binding_mut(South).unwrap().turbo = false;
                mapper.replace(profile.clone());
            }
            mapper.last_input = face_buttons(held);
            let output = mapper.apply_at(Duration::from_millis(time), &[]);
            assert!(!output.button(South).pressed);
            assert_eq!(
                output.button(East).pressed,
                expected && matches!(target, Target::Gamepad { .. })
            );
            assert_eq!(
                mapper.keyboard_state().pressed(Key::N),
                expected && matches!(target, Target::Keyboard { .. })
            );
            assert_eq!(
                mapper.mouse_state().pressed(Action::Left),
                expected && matches!(target, Target::Mouse { .. })
            );
        }
    }
}

#[test]
fn changing_trigger_threshold_does_not_create_a_toggle_press() {
    use GamepadButton::LeftTrigger;
    use GamepadButton::South;
    let device = padnorm_gamepad::models::DEVICES[0];
    let mut profile = Profile::default();
    let layer = &mut profile.layers[0];
    layer.edit_axis(Axis::LeftTrigger).trigger_mut().actuation = Some(80.0);
    let binding = layer.binding_mut(LeftTrigger).unwrap();
    binding.target = Target::Gamepad { gamepad: South };
    binding.toggle = true;
    let mut mapper = Mapper::new(
        profile.clone(),
        device.input_capabilities(),
        Default::default(),
    );
    let mut input = RawInput::default();
    set_button(&mut input, LeftTrigger, 128);
    assert!(!mapper.apply(input, &[]).button(South).pressed);
    profile.layers[0]
        .edit_axis(Axis::LeftTrigger)
        .trigger_mut()
        .actuation = Some(20.0);
    mapper.replace(profile);
    assert!(!mapper.apply(input, &[]).button(South).pressed);
    let mut released = input;
    set_button(&mut released, LeftTrigger, 0);
    mapper.apply(released, &[]);
    assert!(mapper.apply(input, &[]).button(South).pressed);
}

fn dual_input() -> RawInput {
    let mut input = RawInput::default();
    let caps = padnorm_gamepad::models::STEAM_CONTROLLER.input_capabilities();
    for id in caps.touchpads() {
        let pad = &mut input.touchpads[id];
        pad.capability = caps.touchpad(id);
        pad.update([
            Some(padnorm_plugin_api::TouchpadContact {
                id: id as u32,
                x: 0.25,
                y: 0.75,
                pressure: 0.5,
            }),
            None,
        ]);
        set_button(&mut input, caps.touchpad(id).press.unwrap(), 0);
    }
    input
}

#[test]
fn plugin_button_options_match_the_raw_frame_and_follow_each_pads_press_history() {
    use padnorm_plugin_api::Button;
    use padnorm_plugin_api::PhysicalControl;
    use padnorm_plugin_api::RawInputSnapshot;

    let mut input = dual_input();
    set_button(&mut input, GamepadButton::Misc2, 255);
    let raw = RawInputSnapshot::from(&input);
    let options = input.capabilities().press_sources().collect::<Vec<_>>();
    assert_eq!(options.len(), 12);
    assert_eq!(raw.buttons.len(), options.len());
    for source in options {
        let PhysicalControl::Button(id) = source.control() else {
            unreachable!()
        };
        assert_eq!(serde_json::to_value(&id).unwrap(), source.key());
        assert!(raw.buttons.contains_key(&id));
    }
    assert!(raw.buttons[&Button::TouchpadFirstLeftTouch].pressed);
    assert!(raw.buttons[&Button::TouchpadFirstWholeTouch].pressed);
    assert!(!raw.buttons[&Button::TouchpadFirstRightTouch].pressed);
    assert!(!raw.buttons[&Button::TouchpadSecondLeftTouch].pressed);
    assert_eq!(raw.buttons[&Button::TouchpadSecondWholePress].value, 255);
    input.touchpads.second.update([None; 2]);
    assert!(RawInputSnapshot::from(&input).buttons[&Button::TouchpadSecondLeftPress].pressed);
    set_button(&mut input, GamepadButton::Misc2, 0);
    assert!(!RawInputSnapshot::from(&input).buttons[&Button::TouchpadSecondLeftPress].pressed);
}

#[test]
fn dual_touch_and_press_are_independent_across_all_splits() {
    use GamepadButton::*;
    use padnorm_gamepad::models::STEAM_CONTROLLER;
    let caps = STEAM_CONTROLLER.input_capabilities();
    for first in [false, true] {
        for second in [false, true] {
            let mut profile = Profile {
                touchpad_split: Touchpads { first, second },
                ..Default::default()
            };
            let layer = &mut profile.layers[0];
            layer.binding_mut(Misc2).unwrap().target = Guide.into();
            for (pad, split, touch, press) in [
                (&mut layer.touchpads.first, first, South, West),
                (&mut layer.touchpads.second, second, East, North),
            ] {
                let region = if split { &mut pad.left } else { &mut pad.whole };
                region.touch = Some(ButtonBinding::identity(touch));
                region.press = Some(ButtonBinding::identity(press));
            }
            let mut mapper = Mapper::new(profile, caps, Default::default());
            let mut input = dual_input();
            for (l, r) in [(false, false), (true, false), (false, true), (true, true)] {
                set_button(&mut input, Touchpad, u8::from(l) * 255);
                set_button(&mut input, Misc2, u8::from(r) * 255);
                let out = mapper.apply(input, &[]);
                assert_eq!(
                    [South, East, West, North].map(|b| out.button(b).pressed),
                    [!l, !r, l, r]
                );
                assert!(!out.button(Guide).pressed && !out.button(Touchpad).pressed);
                for id in caps.touchpads() {
                    assert_eq!(out.touchpads[id].unwrap()[0].is_some(), [l, r][id as usize]);
                }
                assert!(mapper.remix(&[]) == out);
            }
            // 左板保持在左半区，右板跨过中线后各自抬手并按压。
            let right = &mut input.touchpads.second;
            right.update([
                Some(padnorm_plugin_api::TouchpadContact {
                    x: 0.5,
                    ..right.contacts[0].unwrap()
                }),
                None,
            ]);
            for id in caps.touchpads() {
                input.touchpads[id].update([None; 2]);
            }
            let out = mapper.apply(input, &[]);
            assert!(out.button(West).pressed);
            assert_eq!(out.button(North).pressed, !second);
            assert_eq!(out.button(Touchpad).pressed, second);
            assert!(!out.button(Guide).pressed);
        }
    }
}

#[test]
fn dual_pad_shift_and_async_results_do_not_replay_toggle_or_turbo() {
    use GamepadButton::*;
    let mut registry = Registry::default();
    registry.register(serde_saphyr::from_str("id: pad_probe\nguid: 00000000-0000-4000-8000-00000000000d\nname: {en: Probe}\nbuttons: [{id: action, name: {en: Action}}]").unwrap()).unwrap();
    registry.enable_registered();
    let registry = Arc::new(registry);
    let plugin = registry.button_targets()[0].clone();
    for (index, system) in [
        system::Button::Shift1,
        system::Button::Shift2,
        system::Button::Shift3,
    ]
    .into_iter()
    .enumerate()
    {
        let mut profile = Profile::default();
        profile.layers[0].touchpads.first.whole.touch =
            Some(ButtonBinding::identity(Target::System { system }));
        let layer = &mut profile.layers[index + 1];
        layer.touchpads.second.whole.touch = Some(ButtonBinding {
            toggle: true,
            turbo: true,
            ..ButtonBinding::identity(Target::Plugin {
                plugin: plugin.clone(),
            })
        });
        let mut input = dual_input();
        let caps = input.capabilities();
        let mut mapper = Mapper::new(profile, caps, registry.clone());
        mapper.last_input = input;
        let mut contribution = OutputFrame::default();
        contribution.buttons.insert(
            "action".into(),
            ButtonState {
                pressed: true,
                value: 255,
            },
        );
        for (ms, expected) in [(0, true), (50, false), (100, true)] {
            let out = mapper.apply_at(Duration::from_millis(ms), &[]);
            assert_eq!(mapper.state.shifts.layer, index + 1);
            assert_eq!(out.touchpads.second, Some([None; 2]));
            for _ in 0..2 {
                let frames = mapper.plugin_inputs();
                assert_eq!(frames[0].frame.controls.buttons["action"].pressed, expected);
                assert_eq!(
                    frames[0].frame.raw.touchpads[1].unwrap().contacts,
                    input.touchpads.second.contacts
                );
                assert!(
                    mapper
                        .remix(std::slice::from_ref(&contribution))
                        .button(Touchpad)
                        .pressed
                );
            }
        }
        mapper.take_invalidated_plugins();
        mapper.set_input_capabilities(padnorm_gamepad::models::DUALSENSE.input_capabilities());
        input.touchpads.second = Default::default();
        assert_eq!(mapper.apply(input, &[]).touchpads.second, None);
        assert!(mapper.take_invalidated_plugins().contains(&0));
        assert!(mapper.plugin_inputs()[0].frame.raw.touchpads[1].is_none());
        mapper.set_input_capabilities(caps);
        input = dual_input();
        mapper.apply(input, &[]);
        mapper.detach_plugins(std::iter::once(0));
        let out = mapper.remix(&[contribution]);
        assert!(!out.button(Touchpad).pressed);
        assert_eq!(out.touchpads.second, Some(input.touchpads.second.contacts));
    }
}

#[test]
fn touchpad_consumption_and_reload_follow_region_and_contact_edges() {
    use GamepadButton::East;
    use GamepadButton::South;
    use GamepadButton::Touchpad;
    use GamepadButton::West;
    for device in padnorm_gamepad::models::DEVICES
        .iter()
        .filter(|d| d.touchpads.len() == 1)
    {
        let mut profile = Profile::default();
        let pad = &mut profile.layers[0].touchpads.first;
        pad.whole.touch = Some(ButtonBinding::identity(South));
        pad.whole.press = Some(ButtonBinding::identity(East));
        pad.left.touch = Some(ButtonBinding::identity(West));
        let mut mapper = Mapper::new(
            profile.clone(),
            device.input_capabilities(),
            Default::default(),
        );
        let mut input = RawInput::default();
        set_contacts(&mut input, [[0.2, 0.4], [0.8, 0.4]]);
        let output = mapper.apply(input, &[]);
        assert!(output.button(South).pressed && !output.button(West).pressed);
        assert_eq!(output.touchpads.first.unwrap(), [None; 2]);
        set_button(&mut input, Touchpad, 255);
        let output = mapper.apply(input, &[]);
        assert!(output.button(East).pressed && !output.button(Touchpad).pressed);
        set_button(&mut input, Touchpad, 0);
        profile.touchpad_split.first = true;
        mapper.replace(profile.clone());
        let output = mapper.apply(input, &[]);
        assert_eq!(
            output.touchpads.first.unwrap(),
            [None, input.touchpads.first.contacts[1]]
        );
        assert!(output.button(West).pressed && !output.button(South).pressed);
        profile.layers[0]
            .touchpads
            .first
            .left
            .touch
            .as_mut()
            .unwrap()
            .toggle = true;
        mapper.replace(profile);
        assert!(!mapper.apply(input, &[]).button(West).pressed);
        set_contacts(&mut input, []);
        mapper.apply(input, &[]);
        set_contacts(&mut input, [[0.2, 0.4]]);
        assert!(mapper.apply(input, &[]).button(West).pressed);
    }
}

#[test]
fn live_buttons_follow_sdl_capabilities_across_remaps() {
    use GamepadButton::*;

    let mut input = RawInput::default();
    for button in [DpadUp, DpadDown, Misc2, Touchpad, LeftPaddle2] {
        input.set_control(
            button,
            ButtonState {
                pressed: true,
                value: 255,
            },
        );
    }
    let mut profile = Profile::default();
    let layer = &mut profile.layers[0];
    layer.binding_mut(Misc2).unwrap().target = South.into();
    layer.binding_mut(Touchpad).unwrap().target = East.into();
    layer.touchpads.first.whole.press = Some(ButtonBinding::identity(West));
    layer.touchpads.first.left.touch = Some(ButtonBinding::identity(North));
    let mut mapper = Mapper::new(profile.clone(), input.capabilities(), Arc::default());
    let output = mapper.apply(input, &[]);
    assert!(output.button(South).pressed);
    assert!(output.button(East).pressed);
    assert!(!output.button(West).pressed);
    assert!(output.button(LeftPaddle2).pressed);
    set_contacts(&mut input, []);
    mapper.set_input_capabilities(input.capabilities());
    let output = mapper.apply(input, &[]);
    assert!(!output.button(East).pressed);
    assert!(output.button(West).pressed);
    assert!(!output.button(Touchpad).pressed);
    profile.touchpad_split.first = true;
    mapper.replace(profile);
    let output = mapper.apply(input, &[]);
    assert!(!output.button(East).pressed);
    assert!(!output.button(West).pressed);
    assert!(output.button(Touchpad).pressed);
    let mut touch_only = RawInput::default();
    set_contacts(&mut touch_only, [[0.25, 0.5]]);
    touch_only.touchpads.first.capability.press = None;
    mapper.set_input_capabilities(touch_only.capabilities());
    let output = mapper.apply(touch_only, &[]);
    assert!(output.button(North).pressed);
    assert!(!output.button(Touchpad).pressed);
    mapper.set_input_capabilities(InputCapabilities::new([DpadUp, DpadDown], [], &[]));
    let output = mapper.apply(input, &[]);
    assert!(!output.button(South).pressed);
    assert!(!output.button(East).pressed);
    assert!(!output.button(LeftPaddle2).pressed);
    assert!(output.button(DpadUp).pressed && output.button(DpadDown).pressed);

    let profile = Profile {
        touchpad_split: padnorm_gamepad::Touchpads {
            first: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let shift = ButtonBinding {
        toggle: true,
        ..ButtonBinding::identity(Target::System {
            system: system::Button::Shift1,
        })
    };
    let with_pad = input.capabilities();
    input.touchpads.first = Default::default();
    for (button, capabilities) in [(Misc2, InputCapabilities::default()), (Touchpad, with_pad)] {
        let mut profile = profile.clone();
        *profile.layers[0].binding_mut(button).unwrap() = shift.clone();
        let mut mapper = Mapper::new(profile, input.capabilities(), Arc::default());
        mapper.apply(input, &[]);
        mapper.apply(RawInput::default(), &[]);
        assert_eq!(mapper.state.shifts.layer, 1);
        mapper.set_input_capabilities(capabilities);
        mapper.apply(RawInput::default(), &[]);
        assert_eq!(mapper.state.shifts.layer, 0);
    }
}

#[test]
fn reload_uses_the_same_registry_and_device_capabilities() {
    let mut registry = Registry::default();
    registry
        .register(serde_saphyr::from_str(
            "id: reload_probe\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: Reload}\nbuttons: [{id: action, name: {en: Action}}]\nsticks: [{id: aim, name: {en: Aim}}]\n",
        ).unwrap())
        .unwrap();
    registry.enable_registered();
    let plugin = registry.button_targets()[0].clone();
    let stick = registry.stick_targets()[0].clone();
    let capabilities = InputCapabilities::new(
        [GamepadButton::South, GamepadButton::Touchpad],
        [],
        padnorm_gamepad::models::PLAYSTATION_TOUCHPADS,
    );
    let mut profile = Profile::default();
    let mut mapper = Mapper::new(profile.clone(), capabilities, Arc::new(registry));
    let layer = &mut profile.layers[0];
    layer.binding_mut(GamepadButton::Touchpad).unwrap().target = Target::Plugin {
        plugin: plugin.clone(),
    };
    layer.edit_axis(Axis::LeftStick).stick_mut().plugin = Some(stick);
    mapper.replace(profile.clone());
    assert!(mapper.take_invalidated_plugins().is_empty());
    let mut input = RawInput::default();
    for button in [
        GamepadButton::South,
        GamepadButton::East,
        GamepadButton::Touchpad,
    ] {
        input.set_control(
            button,
            ButtonState {
                pressed: true,
                value: 255,
            },
        );
    }
    input.set_control(
        Axis::LeftStick,
        AxisInput::Stick(padnorm_plugin_api::StickInput {
            position: [0.5, 0.0],
        }),
    );
    let output = mapper.apply(input, &[]);
    assert!(output.button(GamepadButton::South).pressed);
    assert!(output.button(GamepadButton::Touchpad).pressed);
    assert_eq!(output.stick(Axis::LeftStick).position, [0.0; 2]);
    assert!(mapper.plugin_inputs()[0].sources.is_empty());
    profile.layers[0]
        .binding_mut(GamepadButton::South)
        .unwrap()
        .target = Target::Plugin { plugin };

    mapper.replace(profile);

    assert_eq!(mapper.take_invalidated_plugins(), BTreeSet::from([0]));
    let output = mapper.reapply(&[]);
    assert!(output.button(GamepadButton::South).pressed);
    assert_eq!(output.button(GamepadButton::East), ButtonState::default());
}

#[test]
#[cfg(padnorm_desktop)]
fn plugins_without_a_session_skip_input_frame_construction() {
    use crate::plugins::Registry;
    let mut registry = Registry::default();
    registry
        .register(serde_saphyr::from_str("id: skip\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 停用}\nbuttons: [{id: action, name: {en: 动作}}]\nsticks: [{id: axis, name: {en: 摇杆}}]\ntriggers: [{id: pedal, name: {en: 扳机}}]\n").unwrap())
        .unwrap();
    registry.register(serde_saphyr::from_str("id: colors\nguid: 00000000-0000-4000-8000-000000000099\nname: {en: Colors}\nthemes: [{id: blue, name: {en: Blue}}]").unwrap()).unwrap();
    registry.enable_registered();
    let guid = registry.manifests()[0].guid.clone();
    let device = padnorm_gamepad::models::DEVICES[0];
    let mut profile = Profile::default();
    let layer = &mut profile.layers[0];
    layer.binding_mut(GamepadButton::South).unwrap().target = Target::Plugin {
        plugin: registry.button_targets()[0].clone(),
    };
    layer
        .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
        .stick_mut()
        .plugin = Some(registry.stick_targets()[0].clone());
    layer
        .edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
        .trigger_mut()
        .plugin = Some(registry.trigger_targets()[0].clone());
    let mut mapper = Mapper::new(
        profile,
        device.input_capabilities(),
        Arc::new(registry.clone()),
    );
    let mut input = RawInput::default();
    input.set_control(
        GamepadButton::South,
        ButtonState {
            pressed: true,
            value: 255,
        },
    );
    input.set_control(
        GamepadButton::LeftTrigger,
        ButtonState {
            pressed: true,
            value: 128,
        },
    );
    input.set_control(
        Axis::LeftStick,
        AxisInput::Stick(padnorm_plugin_api::StickInput {
            position: [0.5, 0.0],
        }),
    );
    mapper.apply(input, &[]);
    let frames = mapper.plugin_inputs();
    assert_eq!(frames[1], crate::plugins::PluginInput::default());
    assert!(frames[0].frame.controls.buttons.contains_key("action"));
    assert!(frames[0].sources.contains_key("action"));
    assert!(frames[0].curves.contains_key("axis"));
    assert!(frames[0].curves.contains_key("pedal"));
    // 停用后即使仍被绑定引用且有实体输入，占位帧也不得被写入任何动态数据，
    // 否则其变化会击穿逐帧比较门控，让启用插件白收重复输入。
    registry.preferences.entry(guid).or_default().enabled = false;
    mapper.set_plugin_registry(std::sync::Arc::new(registry));
    mapper.apply(input, &[]);
    let frames = mapper.plugin_inputs();
    assert_eq!(
        frames,
        &[
            crate::plugins::PluginInput::default(),
            crate::plugins::PluginInput::default()
        ]
    );
}

#[test]
fn unavailable_plugin_bindings_leave_other_mappings_and_plugins_running() {
    use padnorm_plugin_api::OutputFrame;
    use padnorm_plugin_api::StickContribution;
    use padnorm_plugin_api::TriggerContribution;

    use crate::plugins::Registry;
    let mut registry = Registry::default();
    registry.register(serde_saphyr::from_str("id: healthy\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 正常插件}\nbuttons: [{id: action, name: {en: 动作}}]\nsticks: [{id: assist, name: {en: 摇杆}}]\ntriggers: [{id: trigger, name: {en: 扳机}}]\n").unwrap()).unwrap();
    registry.enable_registered();
    let registry = Arc::new(registry);
    let missing: Target = serde_saphyr::from_str(
        "{plugin: {plugin: 00000000-0000-4000-8000-000000000010, id: button}}",
    )
    .unwrap();
    let missing_stick: crate::plugins::StickTarget =
        serde_saphyr::from_str("{plugin: 00000000-0000-4000-8000-000000000010, id: axis}").unwrap();
    let missing_trigger: crate::plugins::TriggerTarget =
        serde_saphyr::from_str("{plugin: 00000000-0000-4000-8000-000000000010, id: trigger}")
            .unwrap();
    for device in padnorm_gamepad::models::DEVICES {
        let mut profile = Profile::default();
        let (south, east) = (GamepadButton::South, GamepadButton::East);
        let layer = &mut profile.layers[0];
        layer.binding_mut(south).unwrap().target = missing.clone();
        layer.binding_mut(east).unwrap().target = Target::Plugin {
            plugin: registry.button_targets()[0].clone(),
        };
        layer
            .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
            .stick_mut()
            .plugin = Some(missing_stick.clone());
        layer
            .edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
            .trigger_mut()
            .plugin = Some(missing_trigger.clone());
        layer
            .edit_axis(crate::mapping::gamepad::Axis::RightStick)
            .stick_mut()
            .plugin = Some(registry.stick_targets()[0].clone());
        layer
            .edit_axis(crate::mapping::gamepad::Axis::RightTrigger)
            .trigger_mut()
            .plugin = Some(registry.trigger_targets()[0].clone());
        layer
            .edit_axis(crate::mapping::gamepad::Axis::RightStick)
            .stick_mut()
            .inner_deadzone = 10.0;
        layer
            .edit_axis(crate::mapping::gamepad::Axis::RightStick)
            .stick_mut()
            .sensitivity = 2.0;
        layer
            .edit_axis(crate::mapping::gamepad::Axis::RightTrigger)
            .trigger_mut()
            .inner_deadzone = 20.0;
        let mut input = face_buttons(5);
        let position = [0.25, -0.5];
        input.set_control(
            Axis::LeftStick,
            AxisInput::Stick(padnorm_plugin_api::StickInput { position }),
        );
        set_button(&mut input, GamepadButton::LeftTrigger, 50);
        let mut mapper = Mapper::new(profile, device.input_capabilities(), registry.clone());
        let native = mapper.apply(input, &[]);
        let frames = mapper.plugin_inputs();
        assert_eq!(frames.len(), 1);
        assert!(!frames[0].frame.controls.buttons["action"].pressed);
        assert_eq!(frames[0].frame.controls.sticks.len(), 1);
        assert_eq!(frames[0].frame.controls.triggers.len(), 1);
        let contributions = [OutputFrame {
            buttons: BTreeMap::from([(
                "action".into(),
                ButtonState {
                    pressed: true,
                    value: 255,
                },
            )]),
            sticks: BTreeMap::from([(
                "assist".into(),
                StickContribution {
                    position: [0.25, 0.0],
                    ..Default::default()
                },
            )]),
            triggers: BTreeMap::from([(
                "trigger".into(),
                TriggerContribution {
                    delta: 160.0,
                    ..Default::default()
                },
            )]),
        }];
        let mapped = mapper.remix(&contributions);
        for button in [south, east, GamepadButton::West] {
            assert!(mapped.button(button).pressed);
        }
        assert_eq!(mapped.stick(Axis::LeftStick).position, position);
        assert_eq!(mapped.button(GamepadButton::LeftTrigger).value, 50);
        assert!((mapped.stick(Axis::RightStick).position[0] - 1.0 / 3.0).abs() < 1e-12);
        assert_eq!(mapped.button(GamepadButton::RightTrigger).value, 136);
        mapper.detach_plugins(std::iter::once(0));
        assert!(mapper.remix(&contributions) == native);
    }
}

#[test]
fn trigger_plugin_preserves_independent_presses_and_remapped_sources() {
    use padnorm_gamepad::models::DEVICES;
    use padnorm_plugin_api::OutputFrame;
    use padnorm_plugin_api::TriggerContribution;

    use crate::plugins::Registry;

    let mut registry = Registry::default();
    registry
        .register(serde_saphyr::from_str("id: trigger_probe\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 扳机探针}\ntriggers: [{id: fire, name: {en: 扳机}}]\n").unwrap())
        .unwrap();
    registry.enable_registered();

    let left = GamepadButton::LeftTrigger;
    let right = GamepadButton::RightTrigger;
    let mut profile = Profile::default();
    let layer = &mut profile.layers[0];
    layer.binding_mut(left).unwrap().target = right.into();
    layer
        .edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
        .trigger_mut()
        .inner_deadzone = 50.0;
    let trigger = layer
        .edit_axis(crate::mapping::gamepad::Axis::RightTrigger)
        .trigger_mut();
    trigger.plugin = Some(registry.trigger_targets()[0].clone());
    trigger.inner_deadzone = 20.0;
    trigger.actuation = Some(50.0);
    trigger.quick_trigger = true;
    let mut mapper = Mapper::new(profile, DEVICES[0].input_capabilities(), Arc::new(registry));

    let input = |value| {
        let mut input = RawInput::default();
        input.set_control(
            left,
            ButtonState {
                pressed: true,
                value,
            },
        );
        input
    };
    let outputs = |pressed, delta| {
        vec![OutputFrame {
            triggers: BTreeMap::from([(
                "fire".into(),
                TriggerContribution {
                    pressed,
                    delta,
                    ..Default::default()
                },
            )]),
            ..Default::default()
        }]
    };

    assert_eq!(
        mapper.apply(input(64), &[]).button(right),
        ButtonState::default()
    );
    assert_eq!(
        mapper.remix(&outputs(false, 0.0)).button(right),
        ButtonState::default()
    );
    assert_eq!(
        mapper.remix(&outputs(true, 0.0)).button(right),
        ButtonState {
            pressed: true,
            value: 0
        }
    );
    assert_eq!(
        mapper.remix(&outputs(false, 100.0)).button(right),
        ButtonState {
            pressed: false,
            value: 61
        }
    );
    assert_eq!(
        mapper
            .apply(input(180), &outputs(false, 100.0))
            .button(right),
        ButtonState {
            pressed: true,
            value: 105
        }
    );
    assert_eq!(
        mapper.remix(&[]).button(right),
        ButtonState {
            pressed: true,
            value: 105
        }
    );
}

#[test]
fn asynchronous_trigger_delta_uses_the_previous_sample_for_quick_trigger() {
    use padnorm_gamepad::models::DEVICES;
    use padnorm_plugin_api::OutputFrame;
    use padnorm_plugin_api::TriggerContribution;

    use crate::plugins::Registry;

    let mut registry = Registry::default();
    registry
        .register(serde_saphyr::from_str("id: trigger_probe\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 扳机探针}\ntriggers: [{id: fire, name: {en: 扳机}}]\n").unwrap())
        .unwrap();
    registry.enable_registered();
    let mut profile = Profile::default();
    let trigger = profile.layers[0]
        .edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
        .trigger_mut();
    trigger.plugin = Some(registry.trigger_targets()[0].clone());
    trigger.actuation = Some(50.0);
    trigger.quick_trigger = true;
    let registry = std::sync::Arc::new(registry);
    let mut mapper = Mapper::new(
        profile.clone(),
        DEVICES[0].input_capabilities(),
        registry.clone(),
    );
    let trigger = GamepadButton::LeftTrigger;
    let input = |value| {
        let mut input = RawInput::default();
        input.set_control(
            trigger,
            ButtonState {
                pressed: true,
                value,
            },
        );
        input
    };
    let outputs = |delta| {
        vec![OutputFrame {
            triggers: BTreeMap::from([(
                "fire".into(),
                TriggerContribution {
                    delta,
                    ..Default::default()
                },
            )]),
            ..Default::default()
        }]
    };

    assert!(
        mapper
            .apply(input(150), &outputs(0.0))
            .button(trigger)
            .pressed
    );
    assert!(
        !mapper
            .apply(input(130), &outputs(0.0))
            .button(trigger)
            .pressed
    );
    let adjusted = ButtonState {
        pressed: false,
        value: 140,
    };
    assert_eq!(mapper.remix(&outputs(10.0)).button(trigger), adjusted);
    assert_eq!(mapper.remix(&outputs(10.0)).button(trigger), adjusted);
    assert!(
        mapper
            .apply(input(131), &outputs(10.0))
            .button(trigger)
            .pressed
    );

    profile.layers[0]
        .edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
        .trigger_mut()
        .output_mode = crate::mapping::TriggerOutput::Digital;
    let mut mapper = Mapper::new(profile, DEVICES[0].input_capabilities(), registry);
    mapper.apply(input(100), &[]);
    for (delta, pressed, value) in [(50.0, true, 255), (0.0, false, 0), (10.0, true, 255)] {
        let actual = mapper.reapply(&outputs(delta)).button(trigger);
        assert_eq!(actual, ButtonState { pressed, value }, "增量 {delta}");
    }
}

#[test]
#[cfg(padnorm_desktop)]
fn registered_contributions_merge_before_native_encoding_for_all_models() {
    use padnorm_gamepad::models::DEVICES;

    use crate::plugins::Registry;
    use crate::plugins::runtime::Runtime;
    let root = std::env::temp_dir().join(format!("padnorm-pipeline-{}", std::process::id()));
    let directory = root.join("offline/directory-is-not-id");
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("manifest.yaml"), "id: test\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 测试}\nsticks: [{id: aim, name: {en: 摇杆}}]\nbuttons: [{id: action, name: {en: 按钮}}]\ntriggers: [{id: fire, name: {en: 扳机}}]\n").unwrap();
    std::fs::write(
            directory.join("main.lua"),
            r#"
            local stick_curve, trigger_curve
            local function check_curves(input)
                local stick = input.controls.sticks.aim
                local trigger = input.controls.triggers.fire
                assert(stick_curve(0) == 0 and stick_curve(1) == 1)
                assert(math.abs(stick_curve(0.321) - 0.321) < 1e-12)
                assert(math.abs(trigger_curve(0.678) - 0.678) < 1e-12)
                assert(input.raw.axes.left_stick.kind == "stick")
                assert(type(input.raw.axes.left_stick.position[1]) == "number")
                assert(input.raw.axes.left_trigger.kind == "trigger")
                assert(type(input.raw.axes.left_trigger.pressed) == "boolean")
                assert(input.raw.axes.left_stick.curve == nil)
            end
            return {
                init = function(_, host)
                    assert(jit.status())
                    stick_curve, trigger_curve = host.curves.aim, host.curves.fire
                end,
                reset = check_curves,
                process = function(input)
                    check_curves(input)
                    assert(input.controls.sticks.aim and input.controls.buttons.action)
                    return {
                        sticks = { aim = { position = {0.00003, 0.0} } },
                        buttons = { action = { pressed = true, value = input.controls.triggers.fire.value } },
                        triggers = { fire = { pressed = true, delta = 70.0 } },
                    }
                end,
                shutdown = function() end,
            }
        "#,
        )
        .unwrap();
    let mut registry = Registry::load(&root).unwrap();
    registry.enable_registered();
    let registry = Arc::new(registry);
    for device in DEVICES {
        let mut profile = Profile::default();
        let source = device.input_buttons[0];
        for layer in &mut profile.layers {
            layer
                .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
                .stick_mut()
                .plugin = Some(registry.stick_targets()[0].clone());
            layer
                .edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
                .trigger_mut()
                .plugin = Some(registry.trigger_targets()[0].clone());
            layer.binding_mut(source).unwrap().target = Target::Plugin {
                plugin: registry.button_targets()[0].clone(),
            };
        }
        let mut input = RawInput::default();
        set_button(&mut input, GamepadButton::LeftTrigger, 50);
        input.set_control(Axis::LeftStick, AxisInput::Stick(Default::default()));
        let mut mapper = Mapper::new(
            profile.clone(),
            device.input_capabilities(),
            registry.clone(),
        );
        mapper.invalidate_layer_plugins([0, 1]);
        assert_eq!(
            mapper.take_invalidated_plugins(),
            std::collections::BTreeSet::from([0])
        );
        mapper.apply(input, &[]);
        let raw = padnorm_plugin_api::RawInputSnapshot::from(&input);
        let mut runtime = Runtime::new(&registry, padnorm_platform::wait::Wake::new().unwrap());
        runtime.submit_input(mapper.plugin_inputs(), true);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            runtime.poll(Some(Runtime::REPORT_IDLE_INTERVAL));
            assert!(runtime.diagnostics.is_empty(), "{:?}", runtime.diagnostics);
            if runtime.outputs()[0].buttons.contains_key("action") {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "{}工作进程无结果",
                device.id
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        let output = mapper.remix(runtime.outputs());
        assert!((output.stick(Axis::LeftStick).position[0] - 0.00003).abs() < 1e-12);
        assert_eq!(
            output.button(GamepadButton::LeftTrigger),
            ButtonState {
                pressed: true,
                value: 120
            }
        );
        assert!(output.button(source).pressed);
        assert!(
            mapper.remix(runtime.outputs()) == output,
            "异步重合不得累加贡献：{}",
            device.id
        );
        let frames = mapper.plugin_inputs();
        assert_eq!(*frames[0].frame.raw, raw);
        assert_eq!(frames[0].frame.controls.triggers["fire"].value, 50);
        assert!(
            !frames[0].frame.controls.buttons["action"].pressed,
            "插件输出不得反灌逻辑输入"
        );
        // 替换贡献在新实体输入到达、插件尚未回复时仍保持处理后位置。
        let contributions = [padnorm_plugin_api::OutputFrame {
            sticks: BTreeMap::from([(
                "aim".into(),
                padnorm_plugin_api::StickContribution {
                    position: [0.25, -0.125],
                    mix: padnorm_plugin_api::StickMix::Replace,
                },
            )]),
            ..Default::default()
        }];
        let held = mapper.remix(&contributions).stick(Axis::LeftStick);
        let mut moved = input;
        let position = [1.0, -1.0];
        moved.set_control(
            Axis::LeftStick,
            AxisInput::Stick(padnorm_plugin_api::StickInput { position }),
        );
        assert_eq!(
            mapper.apply(moved, &contributions).stick(Axis::LeftStick),
            held
        );
        assert_eq!(mapper.remix(&contributions).stick(Axis::LeftStick), held);
        assert_eq!(mapper.remix(&[]).stick(Axis::LeftStick).position, position);
        assert_eq!(
            mapper.apply(input, &[]).stick(Axis::LeftStick).position,
            [0.0; 2]
        );
        let mut changed = profile;
        changed.layers[0]
            .edit_axis(Axis::LeftStick)
            .stick_mut()
            .sensitivity = 2.0;
        mapper.replace(changed);
        assert!(!mapper.take_invalidated_plugins().is_empty());
    }
    std::fs::remove_dir_all(root).unwrap();
    let config = StickConfig {
        circular: true,
        ..Default::default()
    };
    let position = config
        .with_plugin(
            padnorm_plugin_api::StickInput::default(),
            padnorm_plugin_api::StickContribution {
                position: [2.0, 1.0],
                ..Default::default()
            },
        )
        .position;
    assert!((position[0] / position[1] - 2.0).abs() < 1e-12);
}

#[test]
fn plugin_local_values_follow_input_arbitration() {
    use padnorm_gamepad::models::DEVICES;
    use padnorm_plugin_api::ConfigValue;
    use padnorm_plugin_api::InputFrame;
    use padnorm_plugin_api::StickInput;

    use crate::plugins::Registry;

    const GUID: &str = "00000000-0000-4000-8000-00000000000c";
    let root = std::env::temp_dir().join(format!("padnorm-local-bindings-{}", std::process::id()));
    let directory = root.join("offline/example");
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join("manifest.yaml"),
        format!("id: example\nguid: {GUID}\nname: {{en: Example}}\nconfig_file: config.yaml\nbuttons: [{{id: action, name: {{en: Action}}}}]\nsticks: [{{id: axis, name: {{en: Axis}}}}]\ntriggers: [{{id: pedal, name: {{en: Pedal}}}}]\n"),
    ).unwrap();
    std::fs::write(
        directory.join("config.yaml"),
        "fields: [{id: speed, name: {en: Speed}, scope: binding, type: slider, min: 1, max: 300, value: 50, step: 1}]",
    ).unwrap();
    let mut registry = Registry::load(&root).unwrap();
    registry.register(serde_saphyr::from_str(
        "id: other\nguid: 00000000-0000-4000-8000-00000000000d\nname: {en: Other}\nsticks: [{id: axis, name: {en: Axis}}]\n",
    ).unwrap()).unwrap();
    registry.enable_registered();
    let registry = std::sync::Arc::new(registry);
    let action = registry.button_targets()[0].clone();
    let axis = registry.stick_targets()[0].clone();
    let pedal = registry.trigger_targets()[0].clone();

    for device in DEVICES {
        let mut profile = Profile::default();
        profile.layers[0]
            .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
            .stick_mut()
            .plugin = Some(axis.clone());
        profile.layers[0]
            .edit_axis(crate::mapping::gamepad::Axis::RightStick)
            .stick_mut()
            .plugin = Some(axis.clone());
        assert!(Profile::parse(&profile.to_yaml().unwrap()).is_err());
        profile.layers[0]
            .edit_axis(crate::mapping::gamepad::Axis::RightStick)
            .stick_mut()
            .plugin = Some(registry.stick_targets()[1].clone());
        profile.layers[0]
            .edit_axis(crate::mapping::gamepad::Axis::RightStick)
            .stick_mut()
            .inner_deadzone = 60.0;
        profile.layers[0]
            .edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
            .trigger_mut()
            .plugin = Some(pedal.clone());
        profile.layers[0]
            .edit_axis(crate::mapping::gamepad::Axis::RightTrigger)
            .trigger_mut()
            .plugin = Some(pedal.clone());
        assert!(Profile::parse(&profile.to_yaml().unwrap()).is_err());
        profile.layers[0]
            .edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
            .trigger_mut()
            .plugin = None;
        profile.layers[1]
            .edit_axis(crate::mapping::gamepad::Axis::RightStick)
            .stick_mut()
            .plugin = Some(axis.clone());

        let layer = &mut profile.layers[0];
        for (button, speed) in device.input_buttons[..2].iter().zip([21.0, 42.0]) {
            layer.binding_mut(*button).unwrap().target = Target::Plugin {
                plugin: action.clone(),
            };
            layer.set_plugin_value(
                crate::settings::profile::PluginSlot::Button((*button).into()),
                action.key().clone(),
                "speed".into(),
                ConfigValue::Slider(speed),
                &registry,
            );
        }
        // 局部插件获得原始摇杆向量，主体映射仍各自应用死区。
        layer
            .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
            .stick_mut()
            .inner_deadzone = 60.0;
        layer.set_plugin_value(
            PluginSlot::Axis(crate::mapping::gamepad::Axis::LeftStick),
            axis.key().clone(),
            "speed".into(),
            ConfigValue::Slider(110.0),
            &registry,
        );
        let right_trigger = layer
            .edit_axis(crate::mapping::gamepad::Axis::RightTrigger)
            .trigger_mut();
        right_trigger.actuation = Some(80.0);
        right_trigger.quick_trigger = true;
        let button = *device
            .input_buttons
            .iter()
            .find(|button| button.trigger_axis() == Some(Axis::RightTrigger))
            .unwrap();
        layer.binding_mut(button).unwrap().target = Target::Plugin {
            plugin: action.clone(),
        };
        let yaml = profile.to_yaml().unwrap();
        let profile = Profile::parse(&yaml).unwrap();
        assert!(profile.layers[1].plugin_config().is_empty());
        let mut mapper = Mapper::new(profile, device.input_capabilities(), registry.clone());
        for (pressed, left, right, button_speed) in [
            (2, 0.501, 0.500, Some(42.0)),
            (3, 0.500, 0.501, Some(42.0)),
            (1, 0.500, 0.560, Some(21.0)),
            (0, 0.501, 0.500, None),
        ] {
            let mut input = face_buttons(pressed);
            input.set_control(
                Axis::LeftStick,
                AxisInput::Stick(StickInput {
                    position: [left, 0.0],
                }),
            );
            input.set_control(
                Axis::RightStick,
                AxisInput::Stick(StickInput {
                    position: [-right, 0.0],
                }),
            );
            mapper.apply(input, &[]);
            let frames = mapper.plugin_inputs();
            let frame = &frames[0].frame;
            assert_eq!(frame.controls.sticks["axis"].position, [left, 0.0]);
            assert_eq!(
                frames[1].frame.controls.sticks["axis"].position,
                [-right, 0.0]
            );
            assert_eq!(
                frame.bindings["axis"].config["speed"],
                ConfigValue::Slider(110.0)
            );
            assert_eq!(
                frame.controls.buttons["action"].pressed,
                button_speed.is_some()
            );
            assert_eq!(
                frame
                    .bindings
                    .get("action")
                    .map(|config| config.config["speed"].clone()),
                button_speed.map(ConfigValue::Slider),
            );
            let transported: InputFrame =
                serde_json::from_slice(&serde_json::to_vec(frame).unwrap()).unwrap();
            assert_eq!(transported, *frame);
        }
        for (value, pressed) in [(128, false), (230, true), (160, false), (0, false)] {
            let mut input = RawInput::default();
            set_button(&mut input, GamepadButton::RightTrigger, value);
            let raw = padnorm_plugin_api::RawInputSnapshot::from(&input);
            mapper.apply(input, &[]);
            let frames = mapper.plugin_inputs();
            let frame = &frames[0].frame;
            assert_eq!(
                frame.controls.triggers["pedal"],
                raw.axes[&Axis::RightTrigger].trigger().unwrap()
            );
            assert_eq!(
                frame.controls.buttons["action"],
                ButtonState { pressed, value }
            );
            assert_eq!(frame.bindings.contains_key("action"), value != 0);
            let binding = frame.bindings.get("pedal");
            assert_eq!(
                binding.map(|binding| binding.source.as_str()),
                (value != 0).then_some("right_trigger"),
            );
            if let Some(binding) = binding {
                assert_eq!(binding.config["speed"], ConfigValue::Slider(50.0));
            }
        }
    }
    std::fs::remove_file(directory.join("manifest.yaml")).unwrap();
    std::fs::remove_file(directory.join("config.yaml")).unwrap();
    std::fs::remove_dir(directory).unwrap();
    std::fs::remove_dir(root.join("offline")).unwrap();
    std::fs::remove_dir(root).unwrap();
}

#[test]
fn plugin_targets_collect_many_sources_and_preserve_native_input_for_all_models() {
    let mut registry = crate::plugins::Registry::default();
    registry
            .register(
                serde_saphyr::from_str(
                    "id: example\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 示例}\nbuttons: [{id: action, name: {en: 动作}}]\n",
                )
                .unwrap(),
            )
            .unwrap();
    registry.enable_registered();
    let plugin = registry.button_targets()[0].clone();
    for device in padnorm_gamepad::models::DEVICES {
        let mut profile = Profile::default();
        for source in &device.input_buttons[..2] {
            profile.layers[0].binding_mut(*source).unwrap().target = Target::Plugin {
                plugin: plugin.clone(),
            };
        }
        let mut mapper = Mapper::new(
            profile,
            device.input_capabilities(),
            Arc::new(registry.clone()),
        );
        for (pressed, expected) in [(3, true), (1, true), (0, false)] {
            let input = face_buttons(pressed);
            let output = mapper.apply(input, &[]);
            assert_eq!(
                mapper.plugin_inputs()[0].frame.controls.buttons["action"],
                ButtonState {
                    pressed: expected,
                    value: if expected { 255 } else { 0 }
                }
            );
            for button in [GamepadButton::South, GamepadButton::East] {
                assert_eq!(output.button(button), input.control(button).unwrap());
            }
        }
        mapper.replace(Profile::default());
        assert!(mapper.plugin_inputs()[0].sources.is_empty());
    }
}

#[test]
fn plugins_share_raw_touch_regardless_of_active_button_bindings() {
    let mut registry = Registry::default();
    for (id, suffix, buttons) in [
        (
            "touch",
            "c",
            "[{id: left, name: {en: Left}}, {id: right, name: {en: Right}}]",
        ),
        ("press", "d", "[{id: action, name: {en: Action}}]"),
    ] {
        registry
            .register(
                serde_saphyr::from_str(&format!(
                    "id: {id}\nguid: 00000000-0000-4000-8000-00000000000{suffix}\nname: {{en: Test}}\nbuttons: {buttons}",
                ))
                .unwrap(),
            )
            .unwrap();
    }
    registry.enable_registered();
    let registry = Arc::new(registry);
    let targets = registry.button_targets();
    let left = Some([0.25, 0.375]);
    let right = Some([0.75, 0.5]);
    for split in [false, true] {
        let mut profile = Profile {
            touchpad_split: padnorm_gamepad::Touchpads {
                first: split,
                ..Default::default()
            },
            ..Default::default()
        };
        let touchpad = &mut profile.layers[0].touchpads.first;
        touchpad.left.touch = Some(ButtonBinding::identity(Target::Plugin {
            plugin: targets[0].clone(),
        }));
        touchpad.right.touch = Some(ButtonBinding::identity(Target::Plugin {
            plugin: targets[1].clone(),
        }));
        touchpad.right.press = Some(ButtonBinding::identity(Target::Plugin {
            plugin: targets[2].clone(),
        }));
        let mut input = RawInput::default();
        input.set_control(GamepadButton::Touchpad, ButtonState::default());
        set_contacts(&mut input, []);
        let mut mapper = Mapper::new(profile, input.capabilities(), registry.clone());
        for (contacts, click, pressed) in [
            ([None, right], false, [false, true, false]),
            ([left, right], false, [true, true, false]),
            ([left, None], false, [true, false, false]),
            ([left, None], true, [false, false, false]),
            ([left, right], true, [false, false, true]),
            ([None, None], true, [false, false, true]),
            ([None, None], false, [false, false, false]),
        ] {
            set_contacts(&mut input, contacts.into_iter().flatten());
            input.set_control(
                GamepadButton::Touchpad,
                ButtonState {
                    pressed: click,
                    value: if click { 255 } else { 0 },
                },
            );
            let output = mapper.apply(input, &[]);
            assert_eq!(
                output.button(GamepadButton::Touchpad),
                ButtonState {
                    pressed: click,
                    value: if click { 255 } else { 0 },
                }
            );
            let frames = mapper.plugin_inputs();
            assert_eq!(
                [
                    frames[0].frame.controls.buttons["left"].pressed,
                    frames[0].frame.controls.buttons["right"].pressed,
                    frames[1].frame.controls.buttons["action"].pressed,
                ],
                if split { pressed } else { [false; 3] },
            );
            assert!(Arc::ptr_eq(&frames[0].frame.raw, &frames[1].frame.raw));
            let pad = frames[0].frame.raw.touchpads[0].unwrap();
            assert_eq!(pad.pressed, Some(click));
            assert_eq!(pad.contacts, input.touchpads.first.contacts);
            for (index, point) in contacts.into_iter().enumerate() {
                assert_eq!(
                    pad.contacts
                        .iter()
                        .flatten()
                        .find(|p| usize::from(p.x >= 0.5) == index)
                        .map(|p| [p.x, p.y]),
                    point
                );
            }
            assert_eq!(
                output.touchpads.first.unwrap(),
                if split && !click {
                    [None; 2]
                } else {
                    input.touchpads.first.contacts
                }
            );
        }
        set_contacts(&mut input, left);
        mapper.detach_plugins(std::iter::once(0));
        assert_eq!(
            mapper.apply(input, &[]).touchpads.first.unwrap(),
            input.touchpads.first.contacts
        );
        let frames = mapper.plugin_inputs();
        assert!(frames[0].frame.controls.buttons.is_empty());
        assert!(frames[1].frame.raw.touchpads[0].is_some());
        mapper.set_plugin_registry(registry.clone());
        assert_eq!(
            mapper.apply(input, &[]).touchpads.first.unwrap()[0].is_none(),
            split
        );
        mapper.set_plugin_registry(Arc::default());
        assert_eq!(
            mapper.apply(input, &[]).touchpads.first.unwrap(),
            input.touchpads.first.contacts
        );
    }
}

#[test]
fn shared_plugin_button_ownership_does_not_limit_raw_contact() {
    let root = std::env::temp_dir().join(format!("padnorm-shared-touchpad-{}", std::process::id()));
    let directory = root.join("offline/local");
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join("manifest.yaml"),
        "id: local\nguid: 00000000-0000-4000-8000-00000000000c\nname: {en: Local}\nconfig_file: config.yaml\nbuttons: [{id: action, name: {en: Action}}]",
    ).unwrap();
    std::fs::write(
        directory.join("config.yaml"),
        "fields: [{id: enabled, name: {en: Enabled}, scope: binding, type: toggle, value: true}]",
    )
    .unwrap();
    let mut registry = Registry::load(&root).unwrap();
    registry
        .register(serde_saphyr::from_str("id: shared\nguid: 00000000-0000-4000-8000-00000000000d\nname: {en: Shared}\nbuttons: [{id: action, name: {en: Action}}]").unwrap())
        .unwrap();
    registry.enable_registered();
    let registry = Arc::new(registry);
    let device = padnorm_gamepad::models::DEVICES[0];
    let touch = Some([0.25, 0.5]);
    let moved = Some([0.375, 0.75]);
    for (index, local) in [true, false].into_iter().enumerate() {
        let mut profile = Profile {
            touchpad_split: padnorm_gamepad::Touchpads {
                first: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let target = Target::Plugin {
            plugin: registry.button_targets()[index].clone(),
        };
        let layer = &mut profile.layers[0];
        layer.binding_mut(GamepadButton::South).unwrap().target = target.clone();
        layer.touchpads.first.left.touch = Some(ButtonBinding::identity(target));
        let mut mapper = Mapper::new(profile, device.input_capabilities(), registry.clone());
        let mut contributions = [OutputFrame::default(), OutputFrame::default()];
        contributions[index].buttons.insert(
            "action".into(),
            ButtonState {
                pressed: true,
                value: 255,
            },
        );
        for (button, contact) in [
            (true, None),
            (true, touch),
            (true, moved),
            (true, None),
            (true, touch),
            (false, moved),
            (false, None),
        ] {
            let mut input = RawInput::default();
            set_contacts(&mut input, contact);
            let pressed = ButtonState {
                pressed: button,
                value: if button { 255 } else { 0 },
            };
            input.set_control(GamepadButton::South, pressed);
            mapper.apply(input, &[]);
            let frames = mapper.plugin_inputs();
            let frame = &frames[index].frame;
            assert_eq!(
                frame.controls.buttons["action"].pressed,
                button || contact.is_some()
            );
            assert_eq!(
                frame.raw.touchpads[0]
                    .and_then(|pad| pad.contacts[0])
                    .map(|p| [p.x, p.y]),
                contact,
            );
            let source = if local && button {
                Some("button_south")
            } else if local && contact.is_some() {
                Some("touchpad_first_left_touch")
            } else {
                None
            };
            assert_eq!(
                frame
                    .bindings
                    .get("action")
                    .map(|config| config.source.as_str()),
                source
            );
            let mixed = mapper.remix(&contributions);
            assert_eq!(mixed.button(GamepadButton::South).pressed, !local || button);
            assert_eq!(
                mixed.button(GamepadButton::Touchpad).pressed,
                !local || (!button && contact.is_some())
            );
        }
    }
    std::fs::remove_file(directory.join("manifest.yaml")).unwrap();
    std::fs::remove_file(directory.join("config.yaml")).unwrap();
    std::fs::remove_dir(directory).unwrap();
    std::fs::remove_dir(root.join("offline")).unwrap();
    std::fs::remove_dir(root).unwrap();
}

mod shift_tests {
    use padnorm_gamepad::models::DEVICES;
    use padnorm_gamepad::models::OutputKind;

    use super::RawInput;
    use super::set_button;
    use super::set_contacts;
    use crate::mapping::ButtonBinding;
    use crate::mapping::GamepadButton;
    use crate::mapping::Mapper;
    use crate::mapping::Target;
    use crate::mapping::keyboard::Key as KeyboardKey;
    use crate::mapping::mouse::Action as MouseAction;
    use crate::mapping::system::Button as SystemButton;
    use crate::settings::profile::Profile;

    const SOURCES: [GamepadButton; 3] = [
        GamepadButton::LeftShoulder,
        GamepadButton::RightShoulder,
        GamepadButton::South,
    ];

    fn input(down: [bool; 3]) -> RawInput {
        let mut input = RawInput::default();
        for (button, pressed) in SOURCES.into_iter().zip(down) {
            set_button(&mut input, button, u8::from(pressed) * 255);
        }
        input
    }

    fn profile(toggle: bool) -> Profile {
        let mut profile = Profile::default();
        let [first, second, output] = SOURCES;
        *profile.layers[0].binding_mut(first).unwrap() = ButtonBinding {
            toggle,
            ..ButtonBinding::identity(Target::System {
                system: SystemButton::Shift1,
            })
        };
        profile.layers[1].binding_mut(second).unwrap().target = Target::System {
            system: SystemButton::Shift2,
        };
        for (layer, target) in [
            Target::Keyboard {
                keyboard: KeyboardKey::W,
            },
            Target::Keyboard {
                keyboard: KeyboardKey::E,
            },
            Target::Mouse {
                mouse: MouseAction::Left,
            },
            Target::Keyboard {
                keyboard: KeyboardKey::R,
            },
        ]
        .into_iter()
        .enumerate()
        {
            profile.layers[layer].binding_mut(output).unwrap().target = target;
        }
        profile.validate().unwrap();
        profile
    }

    fn assert_output(mapper: &Mapper, layer: usize) {
        for (index, key) in [KeyboardKey::W, KeyboardKey::E, KeyboardKey::R]
            .into_iter()
            .enumerate()
        {
            let expected = [0, 1, 3][index] == layer;
            assert_eq!(
                mapper.keyboard_state().pressed(key),
                expected,
                "layer={layer}, key={key:?}"
            );
        }
        assert_eq!(mapper.mouse_state().pressed(MouseAction::Left), layer == 2);
    }

    #[cfg(padnorm_desktop)]
    #[test]
    fn output_only_change_and_release_preserve_shift_state() {
        use std::time::Duration;

        use GamepadButton::*;
        use OutputKind::*;
        use padnorm_plugin_api::Axis;

        let device = DEVICES[0];
        let mut settings = profile(true);
        settings.layers[1].binding_mut(East).unwrap().toggle = true;
        settings.layers[1].binding_mut(West).unwrap().turbo = true;
        settings.layers[1]
            .edit_axis(Axis::LeftTrigger)
            .trigger_mut()
            .quick_trigger = true;
        settings.layers[1]
            .edit_axis(Axis::RightTrigger)
            .trigger_mut()
            .inner_deadzone = 20.0;
        let mut mapper = Mapper::new(
            settings.for_output(Xbox360),
            device.input_capabilities(),
            Default::default(),
        );
        mapper.last_input = input([true, false, true]);
        set_button(&mut mapper.last_input, East, 255);
        set_button(&mut mapper.last_input, West, 255);
        set_button(&mut mapper.last_input, LeftTrigger, 180);
        set_button(&mut mapper.last_input, RightTrigger, 60);
        assert!(
            mapper
                .apply_at(Duration::ZERO, &[])
                .button(LeftTrigger)
                .pressed
        );
        set_button(&mut mapper.last_input, SOURCES[0], 0);
        set_button(&mut mapper.last_input, East, 0);
        set_button(&mut mapper.last_input, LeftTrigger, 120);
        let output = mapper.apply_at(Duration::from_millis(10), &[]);
        assert!(!output.button(LeftTrigger).pressed);
        assert!(output.button(RightTrigger).pressed);
        for (kind, time, pulse) in [(NintendoSwitch2Pro, 60, false), (Xbox360, 100, true)] {
            mapper.clear_output();
            assert!(!mapper.keyboard_state().pressed(KeyboardKey::E));
            mapper.replace(settings.for_output(kind));
            let output = mapper.apply_at(Duration::from_millis(time), &[]);
            assert_output(&mapper, 1);
            assert!(output.button(East).pressed);
            assert_eq!(output.button(West).pressed, pulse);
            assert!(!output.button(LeftTrigger).pressed);
            assert_eq!(output.button(RightTrigger).pressed, kind == Xbox360);
        }
        mapper.apply(input([true, false, true]), &[]);
        assert_output(&mapper, 0);
    }

    #[test]
    fn nested_shifts_release_in_both_orders_and_release_old_outputs() {
        for device in DEVICES {
            for release_parent_first in [false, true] {
                let mut mapper = Mapper::new(
                    profile(false),
                    device.input_capabilities(),
                    Default::default(),
                );
                mapper.apply(input([false, false, true]), &[]);
                assert_output(&mapper, 0);
                mapper.apply(input([true, false, true]), &[]);
                assert_output(&mapper, 1);
                mapper.apply(input([true, true, true]), &[]);
                assert_output(&mapper, 2);
                mapper.apply(
                    input([!release_parent_first, release_parent_first, true]),
                    &[],
                );
                assert_output(&mapper, if release_parent_first { 2 } else { 1 });
                mapper.apply(input([false, false, true]), &[]);
                assert_output(&mapper, 0);
            }
        }
    }

    #[test]
    fn toggle_shift_can_be_released_from_another_layer_and_shift0_is_temporary() {
        for device in DEVICES {
            let mut profile = profile(true);
            profile.layers[1].binding_mut(SOURCES[1]).unwrap().target = Target::System {
                system: SystemButton::Shift0,
            };
            let mut mapper = Mapper::new(profile, device.input_capabilities(), Default::default());
            mapper.apply(input([true, false, true]), &[]);
            mapper.apply(input([false, false, true]), &[]);
            assert_output(&mapper, 1);
            mapper.apply(input([false, true, true]), &[]);
            assert_output(&mapper, 0);
            mapper.apply(input([false, false, true]), &[]);
            assert_output(&mapper, 1);
            mapper.apply(input([true, false, true]), &[]);
            assert_output(&mapper, 0);
            mapper.apply(input([false, false, true]), &[]);
            assert_output(&mapper, 0);
        }
    }

    #[test]
    fn remapping_a_held_shift_only_releases_its_own_capture() {
        for device in DEVICES {
            let mut profile = profile(false);
            let mut mapper = Mapper::new(
                profile.clone(),
                device.input_capabilities(),
                Default::default(),
            );
            mapper.apply(input([true, true, true]), &[]);
            assert_output(&mapper, 1);
            mapper.apply(input([true, true, true]), &[]);
            assert_output(&mapper, 1);
            mapper.apply(input([true, false, true]), &[]);
            mapper.apply(input([true, true, true]), &[]);
            assert_output(&mapper, 2);
            profile.layers[1].binding_mut(SOURCES[1]).unwrap().target = Target::System {
                system: SystemButton::Shift3,
            };
            mapper.replace(profile.clone());
            mapper.reapply(&[]);
            assert_output(&mapper, 1);
            profile.layers[0].binding_mut(SOURCES[0]).unwrap().toggle = true;
            mapper.replace(profile);
            mapper.apply(input([true, true, true]), &[]);
            assert_output(&mapper, 0);
            mapper.apply(input([false, false, true]), &[]);
            mapper.apply(input([true, false, true]), &[]);
            assert_output(&mapper, 1);
        }
    }

    #[test]
    fn entering_a_layer_preserves_new_toggle_edges_but_does_not_replay_held_keys() {
        for device in DEVICES {
            for held_before_shift in [false, true] {
                let mut profile = profile(false);
                profile.layers[1].binding_mut(SOURCES[2]).unwrap().toggle = true;
                let mut mapper =
                    Mapper::new(profile, device.input_capabilities(), Default::default());
                mapper.apply(input([false, false, held_before_shift]), &[]);
                mapper.apply(input([true, false, true]), &[]);
                assert_eq!(
                    mapper.keyboard_state().pressed(KeyboardKey::E),
                    !held_before_shift
                );
                assert!(!mapper.keyboard_state().pressed(KeyboardKey::W));
                mapper.apply(input([true, false, false]), &[]);
                assert_eq!(
                    mapper.keyboard_state().pressed(KeyboardKey::E),
                    !held_before_shift
                );
                mapper.apply(input([false, false, false]), &[]);
                assert!(!mapper.keyboard_state().pressed(KeyboardKey::E));
            }
        }
    }

    #[test]
    fn captured_trigger_uses_its_origin_threshold_and_never_leaks_analog_output() {
        use padnorm_plugin_api::ButtonState;

        use crate::plugins::Registry;

        let mut registry = Registry::default();
        registry.register(serde_saphyr::from_str("id: trigger_probe\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 扳机探针}\ntriggers: [{id: captured, name: {en: 系统扳机}}, {id: other, name: {en: 普通扳机}}]\n").unwrap()).unwrap();
        registry.enable_registered();
        for device in DEVICES {
            for side in 0..2 {
                let mut profile = profile(false);
                let trigger = [GamepadButton::LeftTrigger, GamepadButton::RightTrigger][side];
                profile.layers[0].binding_mut(trigger).unwrap().target = Target::System {
                    system: SystemButton::Shift1,
                };
                let axis = trigger.trigger_axis().unwrap();
                profile.layers[0].edit_axis(axis).trigger_mut().actuation = Some(20.0);
                profile.layers[1].edit_axis(axis).trigger_mut().actuation = Some(80.0);
                profile.layers[1]
                    .edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
                    .trigger_mut()
                    .plugin = Some(registry.trigger_targets()[side].clone());
                profile.layers[1]
                    .edit_axis(crate::mapping::gamepad::Axis::RightTrigger)
                    .trigger_mut()
                    .plugin = Some(registry.trigger_targets()[1 - side].clone());
                let mut mapper = Mapper::new(
                    profile,
                    device.input_capabilities(),
                    std::sync::Arc::new(registry.clone()),
                );
                for (travel, layer) in [(255, 1), (128, 1), (100, 1), (0, 0)] {
                    let mut input = input([false, false, true]);
                    let mut values = [17; 2];
                    values[side] = travel;
                    let triggers = [GamepadButton::LeftTrigger, GamepadButton::RightTrigger];
                    for (button, value) in triggers.into_iter().zip(values) {
                        set_button(&mut input, button, value);
                    }
                    let output = mapper.apply(input, &[]);
                    assert_output(&mapper, layer);
                    let values = triggers.map(|button| output.button(button).value);
                    assert_eq!(values[side], 0);
                    assert_eq!(values[1 - side], 17);
                    if layer == 1 {
                        let raw = padnorm_plugin_api::RawInputSnapshot::from(&input);
                        let frames = mapper.plugin_inputs();
                        let frame = &frames[0].frame;
                        assert_eq!(*frame.raw, raw);
                        assert_eq!(
                            frame.raw.axes[&[
                                padnorm_plugin_api::Axis::LeftTrigger,
                                padnorm_plugin_api::Axis::RightTrigger
                            ][side]]
                                .trigger()
                                .unwrap()
                                .value,
                            travel
                        );
                        assert_eq!(
                            frame.controls.triggers["captured"],
                            ButtonState::default(),
                            "{} 第{}个扳机不应向插件泄漏Shift输入",
                            device.id,
                            side
                        );
                        assert_eq!(
                            frame.controls.triggers["other"],
                            ButtonState {
                                pressed: false,
                                value: 17
                            }
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn nested_shift_release_stays_consumed_when_plugin_outputs_are_remixed() {
        for device in DEVICES {
            for side in 0..2 {
                let mut profile = Profile::default();
                profile.layers[0].binding_mut(SOURCES[2]).unwrap().target = Target::System {
                    system: SystemButton::Shift1,
                };
                let trigger = [GamepadButton::LeftTrigger, GamepadButton::RightTrigger][side];
                profile.layers[1].binding_mut(trigger).unwrap().target = Target::System {
                    system: SystemButton::Shift2,
                };
                profile.layers[1]
                    .edit_axis(trigger.trigger_axis().unwrap())
                    .trigger_mut()
                    .actuation = Some(20.0);
                let value = |report: super::GamepadOutput| report.button(trigger).value;
                let mut mapper =
                    Mapper::new(profile, device.input_capabilities(), Default::default());
                for (parent, travel) in [(true, 0), (true, 255), (false, 255), (false, 40)] {
                    let mut report = input([false, false, parent]);
                    set_button(&mut report, trigger, travel);
                    assert_eq!(value(mapper.apply(report, &[])), 0);
                    if travel == 40 {
                        assert_eq!(mapper.state.shifts.layer, 0);
                        for _ in 0..3 {
                            assert_eq!(value(mapper.remix(&[])), 0, "{} side={side}", device.id);
                            assert_eq!(
                                mapper.output.triggers[[
                                    padnorm_plugin_api::Axis::LeftTrigger,
                                    padnorm_plugin_api::Axis::RightTrigger
                                ][side]],
                                padnorm_plugin_api::ButtonState::default()
                            );
                        }
                        // 下一份实体报告即使字节相同，也应重新计算消费结果。
                        assert_eq!(value(mapper.apply(report, &[])), 40);
                    }
                }
            }
        }
    }

    #[test]
    fn captured_touch_obeys_shift_for_bindings_but_remains_readable() {
        use std::sync::Arc;

        use crate::mapping::TouchpadSide;
        use crate::plugins::Registry;

        let mut registry = Registry::default();
        registry
            .register(serde_saphyr::from_str("id: touch_probe\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: Touch}\nbuttons: [{id: action, name: {en: Action}}]").unwrap())
            .unwrap();
        registry.enable_registered();
        let registry = Arc::new(registry);
        for device in DEVICES.iter().filter(|device| device.touchpads.len() == 1) {
            for (side, pass_through_shift) in [
                (TouchpadSide::Left, false),
                (TouchpadSide::Whole, false),
                (TouchpadSide::Whole, true),
            ] {
                let mut profile = profile(false);
                let split = side == TouchpadSide::Left;
                profile.touchpad_split.first = split;
                profile.layers[0].touchpads.first.region_mut(side).touch = Some(ButtonBinding {
                    pass_through_shift,
                    ..ButtonBinding::identity(Target::System {
                        system: SystemButton::Shift1,
                    })
                });
                profile.layers[1].touchpads.first.region_mut(side).touch =
                    Some(ButtonBinding::identity(Target::Plugin {
                        plugin: registry.button_targets()[0].clone(),
                    }));
                let mut mapper = Mapper::new(
                    profile.clone(),
                    device.input_capabilities(),
                    registry.clone(),
                );
                let mut report = input([false, false, true]);
                set_contacts(&mut report, [[0.1, 0.5]]);
                for _ in 0..2 {
                    let output = mapper.apply(report, &[]);
                    assert_output(&mapper, 1);
                    assert_eq!(output.touchpads.first.unwrap(), [None; 2]);
                    let frames = mapper.plugin_inputs();
                    assert_eq!(
                        frames[0].frame.controls.buttons["action"].pressed,
                        pass_through_shift
                    );
                    assert_eq!(
                        frames[0].frame.raw.touchpads[0].unwrap().contacts[0]
                            .unwrap()
                            .x,
                        0.1
                    );
                }
                set_contacts(&mut report, []);
                mapper.apply(report, &[]);
                assert_output(&mapper, 0);
                set_contacts(&mut report, [[0.1, 0.5]]);
                mapper.apply(report, &[]);
                assert_output(&mapper, 1);
                mapper.take_invalidated_plugins();
                profile.layers[0].touchpads.first.region_mut(side).touch = None;
                mapper.replace(profile);
                mapper.reapply(&[]);
                assert_output(&mapper, 0);
                assert!(mapper.take_invalidated_plugins().contains(&0));
            }
        }
    }

    #[test]
    fn reload_keeps_the_last_touch_region_while_click_remains_held() {
        for device in DEVICES.iter().filter(|device| device.touchpads.len() == 1) {
            let mut profile = profile(false);
            profile.touchpad_split.first = true;
            profile.layers[0].touchpads.first.left.press =
                Some(ButtonBinding::identity(Target::Keyboard {
                    keyboard: KeyboardKey::W,
                }));
            let mut mapper = Mapper::new(
                profile.clone(),
                device.input_capabilities(),
                Default::default(),
            );
            let mut report = input([false; 3]);
            set_contacts(&mut report, [[0.1, 0.5]]);
            set_button(&mut report, GamepadButton::Touchpad, 255);
            mapper.apply(report, &[]);
            set_contacts(&mut report, []);
            mapper.apply(report, &[]);
            profile.layers[1].binding_mut(SOURCES[2]).unwrap().toggle = true;
            mapper.replace(profile);
            assert!(mapper.keyboard_state().pressed(KeyboardKey::W));
            let output = mapper.apply(report, &[]);
            assert!(mapper.keyboard_state().pressed(KeyboardKey::W));
            assert!(!output.button(GamepadButton::Touchpad).pressed);
        }
    }
}
