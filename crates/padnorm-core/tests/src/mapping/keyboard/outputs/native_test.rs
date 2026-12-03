use super::*;

#[test]
fn repeated_empty_keyboard_sync_needs_no_system_input() {
    let mut output = KeyboardOutput::new(Output::discard());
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
