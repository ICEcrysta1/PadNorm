use super::*;

#[test]
fn keyboard_events_preserve_physical_key_identity_and_keyup_flags() {
    let mut identities = std::collections::BTreeSet::new();
    for &key in KeyboardKey::ALL {
        let down = keyboard_input(key, true);
        let up = keyboard_input(key, false);
        assert_eq!(down.r#type, INPUT_KEYBOARD);
        let down = unsafe { down.Anonymous.ki };
        let up = unsafe { up.Anonymous.ki };
        assert!(
            identities.insert((down.wVk, down.wScan, down.dwFlags)),
            "{key}"
        );
        assert_eq!((down.wVk, down.wScan), (up.wVk, up.wScan));
        assert_eq!(up.dwFlags, down.dwFlags | KEYEVENTF_KEYUP);
        assert_eq!(down.dwExtraInfo, INPUT_TAG);
        assert_eq!(down.time, 0);
    }
    for (key, scan, extended) in [
        (KeyboardKey::N, 0x31, false),
        (KeyboardKey::ControlLeft, 0x1d, false),
        (KeyboardKey::ControlRight, 0x1d, true),
        (KeyboardKey::Enter, 0x1c, false),
        (KeyboardKey::NumpadEnter, 0x1c, true),
        (KeyboardKey::ArrowLeft, 0x4b, true),
        (KeyboardKey::Numpad4, 0x4b, false),
        (KeyboardKey::PrintScreen, 0x37, true),
    ] {
        let event = unsafe { keyboard_input(key, true).Anonymous.ki };
        assert_eq!(event.wVk, 0);
        assert_eq!(event.wScan, scan);
        assert_eq!(event.dwFlags & KEYEVENTF_EXTENDEDKEY != 0, extended);
    }
    let pause = unsafe { keyboard_input(KeyboardKey::Pause, true).Anonymous.ki };
    assert_eq!((pause.wVk, pause.wScan, pause.dwFlags), (VK_PAUSE, 0, 0));
    let mut output = KeyboardOutput::default();
    // 空状态与重复释放不需要任何系统输入。
    output.sync(KeyboardState::default()).unwrap();
    output.release().unwrap();
    assert!(output.held == KeyboardState::default());
}

#[test]
fn sync_retries_failed_releases_and_stops_after_failed_modifier_press() {
    use KeyboardKey::A;
    use KeyboardKey::B;
    use KeyboardKey::ControlLeft;
    use KeyboardKey::ShiftLeft;

    let mut held = KeyboardState::default();
    held.set(ControlLeft, true);
    held.set(A, true);
    let mut desired = KeyboardState::default();
    desired.set(ShiftLeft, true);
    desired.set(B, true);

    for (failed_event, expected_events) in [
        ((A, false), [(A, false), (ControlLeft, false)]),
        ((ShiftLeft, true), [(A, false), (ShiftLeft, true)]),
    ] {
        let mut events = Vec::new();
        let result = sync_buttons(
            &mut held,
            desired,
            KeyboardKey::ALL,
            true,
            KeyboardState::pressed,
            KeyboardState::set,
            |key, pressed| {
                let event = (key, pressed);
                events.push(event);
                if event == failed_event {
                    return Err(io::Error::other("模拟提交失败"));
                }
                Ok(())
            },
        );
        assert!(result.is_err());
        assert_eq!(events, expected_events);
        assert_eq!(held.pressed(A), failed_event == (A, false));
        assert!(!held.pressed(ControlLeft));
        assert!(!held.pressed(ShiftLeft));
        assert!(!held.pressed(B));
    }
}
