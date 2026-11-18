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
fn mouse_events_encode_buttons_and_signed_wheel_steps_without_release_ticks() {
    for (action, down, up, data) in [
        (
            MouseAction::Left,
            MOUSEEVENTF_LEFTDOWN,
            MOUSEEVENTF_LEFTUP,
            0,
        ),
        (
            MouseAction::Right,
            MOUSEEVENTF_RIGHTDOWN,
            MOUSEEVENTF_RIGHTUP,
            0,
        ),
        (
            MouseAction::Middle,
            MOUSEEVENTF_MIDDLEDOWN,
            MOUSEEVENTF_MIDDLEUP,
            0,
        ),
        (
            MouseAction::X1,
            MOUSEEVENTF_XDOWN,
            MOUSEEVENTF_XUP,
            u32::from(XBUTTON1),
        ),
        (
            MouseAction::X2,
            MOUSEEVENTF_XDOWN,
            MOUSEEVENTF_XUP,
            u32::from(XBUTTON2),
        ),
    ] {
        for (pressed, expected) in [(true, down), (false, up)] {
            let event = mouse_input(action, pressed).unwrap();
            assert_eq!(event.r#type, INPUT_MOUSE);
            let event = unsafe { event.Anonymous.mi };
            assert_eq!((event.dwFlags, event.mouseData), (expected, data));
            assert_eq!((event.dx, event.dy, event.time), (0, 0, 0));
            assert_eq!(event.dwExtraInfo, INPUT_TAG);
        }
    }
    let mut output = MouseOutput::default();
    for (action, flags, delta) in [
        (MouseAction::WheelUp, MOUSEEVENTF_WHEEL, 120),
        (MouseAction::WheelDown, MOUSEEVENTF_WHEEL, -120),
        (MouseAction::WheelLeft, MOUSEEVENTF_HWHEEL, -120),
        (MouseAction::WheelRight, MOUSEEVENTF_HWHEEL, 120),
    ] {
        let event = mouse_input(action, true).unwrap();
        let event = unsafe { event.Anonymous.mi };
        assert_eq!((event.dwFlags, event.mouseData as i32), (flags, delta));
        assert!(mouse_input(action, false).is_none());
        output.held.set(action, true);
    }
    // 释放轮状态和重复空同步不会发送任何系统输入。
    output.sync(output.held).unwrap();
    output.release().unwrap();
    output.release().unwrap();
    assert_eq!(output.held, MouseState::default());
}
