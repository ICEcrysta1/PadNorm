use padnorm_gamepad::GamepadButton;
use padnorm_plugin_api::Axis;
use padnorm_plugin_api::AxisOutput;
use padnorm_plugin_api::ButtonState;

use super::*;

#[test]
fn switch_pro_targets_match_each_native_button_bit() {
    use GamepadButton::*;
    // 按协议位逐个按下，避免组合掩码掩盖按键互换。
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
        OutputKind::Switch2Pro.output_buttons(),
        buttons.map(|(button, _)| button)
    );
    for (button, bit) in buttons {
        let mut output = GamepadOutput::default();
        let pressed = ButtonState {
            pressed: true,
            value: 255,
        };
        if let Some(axis) = button.trigger_axis() {
            output.axes[axis] = AxisOutput::Trigger(pressed);
        } else {
            output.buttons[button.into()] = pressed;
        }
        let report = switch::DeviceState::from_mapped(&output, &Sample::default());
        assert_eq!(report.buttons, 1 << bit, "{button}");
    }
}

#[test]
fn stick_resolution_and_trigger_travel_follow_the_virtual_protocol() {
    let mut output = GamepadOutput::default();
    let sample = Sample::default();
    let mut stick = output.stick(Axis::LeftStick);
    assert_eq!(
        switch::DeviceState::from_mapped(&output, &sample).sticks,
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
    let ds = dualsense::from_mapped(OutputKind::DualSense.output_buttons(), &output, &sample);
    assert_eq!(ds.sticks, [0; 4]);
    let ds4 = dualsense::Ds4State::from_mapped(&output, &sample);
    assert_eq!(ds4.sticks, ds.sticks);
    assert_eq!(ds4.triggers, [23, 91]);
    let ns = switch::DeviceState::from_mapped(&output, &sample);
    assert_eq!(ns.sticks[0], [2049, 2047]);
    assert_eq!(ns.buttons, 0x20);
    stick.position = [-1.0, 1.0];
    output.axes[Axis::LeftStick] = AxisOutput::Stick(stick);
    assert_eq!(
        switch::DeviceState::from_mapped(&output, &sample).sticks[0],
        [0, 4095]
    );
    assert_eq!(
        xbox::OutputReport::from_mapped(&output).left_stick,
        [i16::MIN, i16::MAX]
    );
    assert_eq!(
        dualsense::Ds4State::from_mapped(&output, &sample).sticks,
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
    let sample = Sample {
        contacts: [Some([0.25, 0.5]), None],
        gyro: [1_f32.to_radians(), 0.0, 0.0],
        accel: [0.0, 9.80665, 0.0],
        ..Default::default()
    };
    let ds = dualsense::from_mapped(OutputKind::DualSense.output_buttons(), &output, &sample);
    assert_eq!(ds.buttons, 0x70020);
    let ds4 = dualsense::Ds4State::from_mapped(&output, &sample);
    assert_eq!(std::mem::size_of_val(&ds4), 34);
    assert_eq!(ds4.buttons, 0x23);
    assert_eq!(ds4.dpad, 9);
    assert_eq!(ds4.contacts[0].y, 471);
    assert_eq!(ds4.gyro[0], 16);
    let ns = switch::DeviceState::from_mapped(&output, &sample);
    assert_eq!(std::mem::size_of_val(&ns), 24);
    assert_eq!(ns.buttons, 0xb0a01);
    assert_eq!(ns.accel, [0, 0, 4096]);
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
fn dualsense_filters_edge_buttons_opposites_and_consumed_contacts() {
    use std::mem::offset_of;
    use std::mem::size_of;

    use GamepadButton::*;
    use dualsense::Contact;
    use dualsense::DeviceState;
    assert_eq!(size_of::<DeviceState>(), 36);
    assert_eq!(offset_of!(DeviceState, contacts), 12);
    assert_eq!(offset_of!(DeviceState, gyro), 24);
    let mut output = GamepadOutput {
        suppress_touch: [true, false],
        ..Default::default()
    };
    for button in [LeftPaddle1, DpadUp, DpadDown, DpadRight] {
        output.buttons[button.into()].pressed = true;
    }
    let sample = Sample {
        contacts: [Some([0.25, 0.75]), Some([0.75, 0.5])],
        gyro: [std::f32::consts::PI, 0.0, 0.0],
        accel: [0.0, 9.80665, -9.80665],
        ..Default::default()
    };
    let encode = |kind: OutputKind| dualsense::from_mapped(kind.output_buttons(), &output, &sample);
    let state = encode(OutputKind::DualSense);
    assert_eq!(state.buttons, 0);
    assert_eq!(encode(OutputKind::DualSenseEdge).buttons, 0x400000);
    assert_eq!(state.dpad, 8);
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
    let mut packet = switch::OutputState {
        flags: 1,
        ..Default::default()
    };
    packet.left[..6].copy_from_slice(&[0x50, 0, 0x34, 0x02, 0, 0x45]);
    unsafe { switch::feedback(handle, packet) };
    assert_eq!(target.latest().motors, [0x45, 0x23]);
    unsafe {
        switch::feedback(
            handle,
            switch::OutputState {
                flags: 1,
                ..Default::default()
            },
        )
    };
    assert_eq!(target.latest().motors, [0; 2]);
}
