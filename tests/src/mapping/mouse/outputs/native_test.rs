use super::*;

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
