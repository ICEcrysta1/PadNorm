use padnorm_gamepad::GamepadButton;
use padnorm_plugin_api::Axis;
use padnorm_plugin_api::AxisOutput;
use padnorm_plugin_api::ButtonState;
use padnorm_plugin_api::TouchpadContact;

use super::dualsense::Encoder;
use super::*;

fn contact(id: u32, x: f32) -> Option<TouchpadContact> {
    Some(TouchpadContact {
        id,
        x,
        y: 0.5,
        pressure: 1.0,
    })
}

// 每次只按一个键，避免组合掩码掩盖按键互换。
fn single_button(button: GamepadButton) -> GamepadOutput {
    use GamepadButton::*;
    let mut output = GamepadOutput::default();
    let pressed = ButtonState {
        pressed: true,
        value: 255,
    };
    match button {
        LeftTrigger => output.axes[Axis::LeftTrigger] = AxisOutput::Trigger(pressed),
        RightTrigger => output.axes[Axis::RightTrigger] = AxisOutput::Trigger(pressed),
        _ => output.buttons[button.into()] = pressed,
    }
    output
}

fn expected_triggers(button: GamepadButton) -> [u8; 2] {
    match button {
        GamepadButton::LeftTrigger => [255, 0],
        GamepadButton::RightTrigger => [0, 255],
        _ => [0, 0],
    }
}

#[test]
fn nintendo_switch_2_pro_targets_match_each_native_button_bit() {
    use GamepadButton::*;
    let buttons = [
        (South, 0),
        (East, 1),
        (West, 2),
        (North, 3),
        (DpadUp, 11),
        (DpadRight, 9),
        (DpadDown, 8),
        (DpadLeft, 10),
        (LeftShoulder, 12),
        (RightShoulder, 4),
        (LeftTrigger, 13),
        (RightTrigger, 5),
        (LeftStick, 15),
        (RightStick, 7),
        (Back, 14),
        (Start, 6),
        (Guide, 16),
        (Misc1, 17),
        (Misc2, 20),
        (LeftPaddle1, 19),
        (RightPaddle1, 18),
    ];
    assert_eq!(
        OutputKind::NintendoSwitch2Pro.output_buttons(),
        buttons.map(|(button, _)| button)
    );
    for (button, bit) in buttons {
        let report = nintendo_switch_pro::DeviceState::from_mapped(&single_button(button));
        assert_eq!(report.buttons, 1 << bit, "{button}");
    }
}

#[test]
fn xbox_targets_match_each_native_button_and_trigger() {
    use GamepadButton::*;
    // Xbox 360 的扳机只传行程，不占按键位。
    let buttons = [
        (South, 0x1000),
        (East, 0x2000),
        (West, 0x4000),
        (North, 0x8000),
        (DpadUp, 0x0001),
        (DpadRight, 0x0008),
        (DpadDown, 0x0002),
        (DpadLeft, 0x0004),
        (LeftShoulder, 0x0100),
        (RightShoulder, 0x0200),
        (LeftTrigger, 0),
        (RightTrigger, 0),
        (LeftStick, 0x0040),
        (RightStick, 0x0080),
        (Back, 0x0020),
        (Start, 0x0010),
        (Guide, 0x0400),
    ];
    assert_eq!(
        OutputKind::Xbox360.output_buttons(),
        buttons.map(|(button, _)| button)
    );
    for (button, mask) in buttons {
        let report = xbox::OutputReport::from_mapped(&single_button(button));
        assert_eq!(report.buttons, mask, "{button}");
        assert_eq!(
            [report.left_trigger, report.right_trigger],
            expected_triggers(button),
            "{button}"
        );
    }
}

#[test]
fn playstation_targets_match_each_native_button_dpad_and_trigger() {
    use GamepadButton::*;
    use OutputKind::*;
    // VIIPER 接收独立的方向位掩码，DS4 的 USB 方向枚举由库内转换。
    let common = [
        (South, 0x0020, 0),
        (East, 0x0040, 0),
        (West, 0x0010, 0),
        (North, 0x0080, 0),
        (DpadUp, 0, 1),
        (DpadRight, 0, 8),
        (DpadDown, 0, 2),
        (DpadLeft, 0, 4),
        (LeftShoulder, 0x0100, 0),
        (RightShoulder, 0x0200, 0),
        (LeftTrigger, 0x0400, 0),
        (RightTrigger, 0x0800, 0),
        (LeftStick, 0x4000, 0),
        (RightStick, 0x8000, 0),
        (Back, 0x1000, 0),
        (Start, 0x2000, 0),
    ];
    let ds4 = [(Guide, 0x0001, 0), (Touchpad, 0x0002, 0)];
    let ds5 = [
        (Guide, 0x010000, 0),
        (Misc1, 0x040000, 0),
        (Touchpad, 0x020000, 0),
    ];
    let edge = [
        (LeftPaddle1, 0x400000, 0),
        (RightPaddle1, 0x800000, 0),
        (LeftPaddle2, 0x100000, 0),
        (RightPaddle2, 0x200000, 0),
    ];
    for (kind, buttons) in [
        (DualShock4, [common.as_slice(), &ds4].concat()),
        (DualSense, [common.as_slice(), &ds5].concat()),
        (DualSenseEdge, [common.as_slice(), &ds5, &edge].concat()),
    ] {
        assert_eq!(kind.output_buttons().len(), buttons.len(), "{kind:?}");
        for button in GamepadButton::ALL {
            let expected = buttons
                .iter()
                .find_map(|&(key, mask, dpad)| (key == button).then_some((mask, dpad)));
            assert_eq!(
                kind.supports_button(button),
                expected.is_some(),
                "{kind:?} {button}"
            );
            let output = single_button(button);
            let actual = if kind == DualShock4 {
                let report = Encoder::default().dualshock4(&output);
                (u32::from(report.buttons), report.dpad, report.triggers)
            } else {
                let report = Encoder::default().dualsense(kind.output_buttons(), &output);
                (report.buttons, report.dpad, report.triggers)
            };
            let (mask, dpad) = expected.unwrap_or_default();
            assert_eq!(
                actual,
                (mask, dpad, expected_triggers(button)),
                "{kind:?} {button}"
            );
        }
    }
}

#[test]
fn stick_resolution_and_trigger_travel_follow_the_virtual_protocol() {
    let mut output = GamepadOutput::default();
    let mut stick = output.stick(Axis::LeftStick);
    assert_eq!(
        nintendo_switch_pro::DeviceState::from_mapped(&output).sticks,
        [[2048; 2]; 2]
    );
    // 同一段微小行程：8 位仍处于中心，12 位移动 1 个刻度，16 位移动 16 个刻度。
    stick.position = [1.0 / 2048.0, -1.0 / 2048.0];
    output.axes[Axis::LeftStick] = AxisOutput::Stick(stick);
    output.axes[Axis::LeftTrigger] = AxisOutput::Trigger(ButtonState {
        value: 23,
        pressed: false,
    });
    output.axes[Axis::RightTrigger] = AxisOutput::Trigger(ButtonState {
        value: 91,
        pressed: true,
    });
    let xbox = xbox::OutputReport::from_mapped(&output);
    assert_eq!(xbox.left_stick, [16, -16]);
    assert_eq!([xbox.left_trigger, xbox.right_trigger], [23, 91]);
    let ds = Encoder::default().dualsense(OutputKind::DualSense.output_buttons(), &output);
    assert_eq!(ds.sticks, [0; 4]);
    assert_eq!(ds.buttons, 0x0800);
    assert_eq!(ds.triggers, [23, 91]);
    let ds4 = Encoder::default().dualshock4(&output);
    assert_eq!(ds4.sticks, ds.sticks);
    assert_eq!(ds4.buttons, 0x0800);
    assert_eq!(ds4.triggers, [23, 91]);
    let nintendo_switch_2_pro = nintendo_switch_pro::DeviceState::from_mapped(&output);
    assert_eq!(nintendo_switch_2_pro.sticks[0], [2049, 2047]);
    assert_eq!(nintendo_switch_2_pro.buttons, 0x20);
    stick.position = [-1.0, 1.0];
    output.axes[Axis::LeftStick] = AxisOutput::Stick(stick);
    assert_eq!(
        nintendo_switch_pro::DeviceState::from_mapped(&output).sticks[0],
        [0, 4095]
    );
    assert_eq!(
        xbox::OutputReport::from_mapped(&output).left_stick,
        [i16::MIN, i16::MAX]
    );
    assert_eq!(
        Encoder::default().dualshock4(&output).sticks,
        [-128, -128, 0, 0]
    );
}

#[test]
fn new_reports_use_their_native_button_masks_touch_and_sensor_units() {
    use GamepadButton::*;
    let mut output = GamepadOutput::default();
    for button in [
        South,
        DpadUp,
        DpadRight,
        Guide,
        Misc1,
        Touchpad,
        LeftPaddle1,
    ] {
        output.buttons[button.into()].pressed = true;
    }
    let output = GamepadOutput {
        touchpads: padnorm_gamepad::Touchpads {
            first: Some([contact(1, 0.25), None]),
            ..Default::default()
        },
        gyro: [1_f32.to_radians(), 0.0, 0.0],
        accel: [0.0, 9.80665, 0.0],
        ..output
    };
    let ds = Encoder::default().dualsense(OutputKind::DualSense.output_buttons(), &output);
    assert_eq!(ds.buttons, 0x70020);
    let ds4 = Encoder::default().dualshock4(&output);
    assert_eq!(std::mem::size_of_val(&ds4), 34);
    assert_eq!(ds4.buttons, 0x23);
    assert_eq!(ds4.dpad, 9);
    assert_eq!(ds4.contacts[0].y, 471);
    assert_eq!(ds4.gyro[0], 16);
    let nintendo_switch_2_pro = nintendo_switch_pro::DeviceState::from_mapped(&output);
    assert_eq!(std::mem::size_of_val(&nintendo_switch_2_pro), 24);
    assert_eq!(nintendo_switch_2_pro.buttons, 0xb0a01);
    assert_eq!(nintendo_switch_2_pro.accel, [0, 0, 4096]);
}

#[test]
fn quantization_preserves_xbox_precision_and_never_rounds_outside_a_circle() {
    use padnorm_plugin_api::Quantization;
    use padnorm_plugin_api::StickBoundary;
    use padnorm_plugin_api::StickOutput;
    let mut stick = StickOutput {
        position: [0.0; 2],
        boundary: StickBoundary::Square,
        quantization: Quantization::Nearest,
    };
    for value in i16::MIN..=i16::MAX {
        stick.position = [padnorm_gamepad::decode_i16(value); 2];
        assert_eq!(quantization::quantize::<16>(stick), [i32::from(value); 2]);
    }
    stick.boundary = StickBoundary::Circle;
    for x in -128..=127 {
        for y in -128..=127 {
            let position = [x, y].map(f64::from);
            let radius = position[0].hypot(position[1]).max(127.0);
            stick.position = position.map(|value| value / radius);
            for (offsets, half) in [
                (quantization::quantize::<8>(stick), 128_i64),
                (quantization::quantize::<12>(stick), 2048),
                (quantization::quantize::<16>(stick), 32768),
            ] {
                let [dx, dy] = offsets.map(i64::from);
                let [sx, sy] = offsets.map(|offset| if offset < 0 { half } else { half - 1 });
                assert!(
                    dx * dx * sy * sy + dy * dy * sx * sx <= sx * sx * sy * sy,
                    "{stick:?} -> {offsets:?}"
                );
            }
        }
    }
}

#[test]
fn protocols_preserve_directions_and_playstation_keeps_native_contact_slots() {
    use std::mem::offset_of;
    use std::mem::size_of;

    use GamepadButton::*;
    use dualsense::Contact;
    use dualsense::DeviceState;
    assert_eq!(size_of::<DeviceState>(), 36);
    assert_eq!(offset_of!(DeviceState, contacts), 12);
    assert_eq!(offset_of!(DeviceState, gyro), 24);
    let mut output = GamepadOutput {
        touchpads: padnorm_gamepad::Touchpads {
            first: Some([None, contact(1, 0.75)]),
            ..Default::default()
        },
        gyro: [std::f32::consts::PI, 0.0, 0.0],
        accel: [0.0, 9.80665, -9.80665],
        ..Default::default()
    };
    for button in [LeftPaddle1, DpadUp, DpadDown, DpadRight, DpadLeft] {
        output.buttons[button.into()].pressed = true;
    }
    assert_eq!(xbox::OutputReport::from_mapped(&output).buttons, 0xf);
    assert_eq!(
        nintendo_switch_pro::DeviceState::from_mapped(&output).buttons & 0xf00,
        0xf00
    );
    assert_eq!(Encoder::default().dualshock4(&output).dpad, 0xf);
    let encode = |kind: OutputKind| Encoder::default().dualsense(kind.output_buttons(), &output);
    let state = encode(OutputKind::DualSense);
    assert_eq!(state.buttons, 0);
    assert_eq!(encode(OutputKind::DualSenseEdge).buttons, 0x400000);
    assert_eq!(state.dpad, 0xf);
    assert_eq!(encode(OutputKind::DualSenseEdge).dpad, 0xf);
    assert_eq!(
        state.contacts,
        [
            Contact::default(),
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

#[test]
fn dual_touchpads_use_opposite_halves_and_prefer_separate_slots() {
    use OutputKind::*;
    use padnorm_gamepad::Touchpads;
    for (left, right) in [(true, true), (false, true), (true, false), (false, false)] {
        let mut output = GamepadOutput {
            touchpads: Touchpads {
                first: Some([contact(1, 0.5).filter(|_| left), None]),
                second: Some([contact(2, 0.5).filter(|_| right), None]),
            },
            ..Default::default()
        };
        output.buttons[GamepadButton::South.into()].pressed = true;
        for kind in [DualSense, DualSenseEdge, DualShock4] {
            let contacts = if kind == DualShock4 {
                Encoder::default().dualshock4(&output).contacts
            } else {
                Encoder::default()
                    .dualsense(kind.output_buttons(), &output)
                    .contacts
            };
            for (contact, (active, x)) in contacts.into_iter().zip([(left, 480), (right, 1440)]) {
                assert_eq!(contact.active, u8::from(active));
                assert_eq!(contact.x, if active { x } else { 0 });
                assert_eq!(
                    contact.y,
                    if !active {
                        0
                    } else if kind == DualShock4 {
                        471
                    } else {
                        535
                    }
                );
            }
        }
        assert_ne!(xbox::OutputReport::from_mapped(&output).buttons, 0);
        assert_ne!(
            nintendo_switch_pro::DeviceState::from_mapped(&output).buttons,
            0
        );
    }
}

#[test]
fn dual_touchpads_keep_active_slots_and_admit_oldest_waiting_contact() {
    for kind in [
        OutputKind::DualShock4,
        OutputKind::DualSense,
        OutputKind::DualSenseEdge,
    ] {
        let mut encoder = Encoder::default();
        let mut frame = |first, second, pending| {
            let output = GamepadOutput {
                touchpads: padnorm_gamepad::Touchpads {
                    first: Some(first),
                    second: Some(second),
                },
                ..Default::default()
            };
            let contacts = if kind == OutputKind::DualShock4 {
                encoder.dualshock4(&output).contacts
            } else {
                encoder.dualsense(kind.output_buttons(), &output).contacts
            };
            assert_eq!(encoder.pending_contacts, pending);
            contacts.map(|c| (c.active != 0).then_some(c.x))
        };
        // 右板两指先到，原生槽的顺序与接触顺序相反，后续编号跨过回绕点。
        let right = [contact(u32::MAX, 0.25), contact(u32::MAX - 1, 0.5)];
        let left = [contact(1, 0.25), contact(0, 0.75)];
        assert_eq!(frame(left, right, false), [Some(1200), Some(1440)]);
        let moved = [contact(u32::MAX, 0.5), None];
        assert_eq!(frame(left, moved, true), [Some(1440), None]);
        assert_eq!(frame(left, moved, false), [Some(1440), Some(720)]);
        assert_eq!(frame(left, [None; 2], true), [None, Some(720)]);
        assert_eq!(frame(left, [None; 2], false), [Some(240), Some(720)]);
        assert_eq!(frame([None, left[1]], [None; 2], false), [None, Some(720)]);
        assert_eq!(frame([None; 2], [None; 2], false), [None; 2]);
    }
}

#[test]
fn partial_feedback_updates_preserve_other_channels() {
    let handle = usize::MAX;
    let target = FeedbackTarget::new(handle).unwrap();
    unsafe {
        dualsense::ds4_feedback(handle, 1, 5, 9, 0, 0, 0, 0, 0);
        dualsense::ds4_feedback(handle, 2, 0, 0, 1, 2, 3, 0, 0);
    }
    assert_eq!(target.latest().motors, [9, 5]);
    assert_eq!(target.latest().color, Some([1, 2, 3]));
    let send = |flags, large| {
        let output = dualsense::OutputState {
            flags,
            small: 7,
            large,
            color: [0; 3],
            player_leds: 0,
            triggers: [[0; 33]; 2],
        };
        assert_eq!(std::mem::size_of_val(&output), 75);
        unsafe { dualsense::feedback(handle, output) };
    };
    send([1, 0, 0], 11);
    assert_eq!(target.latest().motors, [11, 7]);
    assert_eq!(target.latest().color, Some([1, 2, 3]));
    send([0, 0, 4], 13);
    send([0, 4, 0], 0);
    assert_eq!(target.latest().motors, [13, 7]);
    assert_eq!(target.latest().color, Some([0; 3]));
    let mut packet = nintendo_switch_pro::OutputState {
        flags: 1,
        ..Default::default()
    };
    packet.left[..6].copy_from_slice(&[0x50, 0, 0x34, 0x02, 0, 0x45]);
    unsafe { nintendo_switch_pro::feedback(handle, packet) };
    assert_eq!(target.latest().motors, [0x45, 0x23]);
    unsafe {
        nintendo_switch_pro::feedback(
            handle,
            nintendo_switch_pro::OutputState {
                flags: 1,
                ..Default::default()
            },
        )
    };
    assert_eq!(target.latest().motors, [0; 2]);
    unsafe { xbox::rumble(handle, 6, 7) };
    assert_eq!(target.latest().motors, [6, 7]);
    assert_eq!(target.latest().color, Some([0; 3]));
}
