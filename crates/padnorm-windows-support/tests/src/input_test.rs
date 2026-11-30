use super::*;

#[test]
fn keyboard_events_preserve_physical_key_identity_and_keyup_flags() {
    let mut identities = std::collections::BTreeSet::new();
    for key in [
        "ControlLeft",
        "ControlRight",
        "ShiftLeft",
        "ShiftRight",
        "AltLeft",
        "AltRight",
        "MetaLeft",
        "MetaRight",
        "A",
        "B",
        "C",
        "D",
        "E",
        "F",
        "G",
        "H",
        "I",
        "J",
        "K",
        "L",
        "M",
        "N",
        "O",
        "P",
        "Q",
        "R",
        "S",
        "T",
        "U",
        "V",
        "W",
        "X",
        "Y",
        "Z",
        "Digit0",
        "Digit1",
        "Digit2",
        "Digit3",
        "Digit4",
        "Digit5",
        "Digit6",
        "Digit7",
        "Digit8",
        "Digit9",
        "Escape",
        "F1",
        "F2",
        "F3",
        "F4",
        "F5",
        "F6",
        "F7",
        "F8",
        "F9",
        "F10",
        "F11",
        "F12",
        "F13",
        "F14",
        "F15",
        "F16",
        "F17",
        "F18",
        "F19",
        "F20",
        "F21",
        "F22",
        "F23",
        "F24",
        "PrintScreen",
        "ScrollLock",
        "Pause",
        "Backquote",
        "Minus",
        "Equal",
        "Backspace",
        "Tab",
        "BracketLeft",
        "BracketRight",
        "Backslash",
        "CapsLock",
        "Semicolon",
        "Quote",
        "Enter",
        "Comma",
        "Period",
        "Slash",
        "Space",
        "ContextMenu",
        "Insert",
        "Delete",
        "Home",
        "End",
        "PageUp",
        "PageDown",
        "ArrowUp",
        "ArrowDown",
        "ArrowLeft",
        "ArrowRight",
        "NumLock",
        "Numpad0",
        "Numpad1",
        "Numpad2",
        "Numpad3",
        "Numpad4",
        "Numpad5",
        "Numpad6",
        "Numpad7",
        "Numpad8",
        "Numpad9",
        "NumpadDivide",
        "NumpadMultiply",
        "NumpadSubtract",
        "NumpadAdd",
        "NumpadEnter",
        "NumpadDecimal",
        "IntlBackslash",
        "VolumeMute",
        "VolumeDown",
        "VolumeUp",
        "MediaPlayPause",
        "MediaStop",
        "MediaTrackNext",
        "MediaTrackPrevious",
    ] {
        let down = keyboard_input(key, true).unwrap();
        let up = keyboard_input(key, false).unwrap();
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
        ("N", 0x31, false),
        ("ControlLeft", 0x1d, false),
        ("ControlRight", 0x1d, true),
        ("Enter", 0x1c, false),
        ("NumpadEnter", 0x1c, true),
        ("ArrowLeft", 0x4b, true),
        ("Numpad4", 0x4b, false),
        ("PrintScreen", 0x37, true),
    ] {
        let event = unsafe { keyboard_input(key, true).unwrap().Anonymous.ki };
        assert_eq!(event.wVk, 0);
        assert_eq!(event.wScan, scan);
        assert_eq!(event.dwFlags & KEYEVENTF_EXTENDEDKEY != 0, extended);
    }
    let pause = unsafe { keyboard_input("Pause", true).unwrap().Anonymous.ki };
    assert_eq!((pause.wVk, pause.wScan, pause.dwFlags), (VK_PAUSE, 0, 0));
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
    }
}
