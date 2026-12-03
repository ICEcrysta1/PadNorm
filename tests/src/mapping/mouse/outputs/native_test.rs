use super::*;

#[test]
fn repeated_mouse_release_clears_wheel_edges_without_system_input() {
    let mut output = MouseOutput::new(Output::discard());
    for action in [
        MouseAction::WheelUp,
        MouseAction::WheelDown,
        MouseAction::WheelLeft,
        MouseAction::WheelRight,
    ] {
        output.held.set(action, true);
    }
    // 释放轮状态和重复空同步不会发送任何系统输入。
    output.sync(output.held).unwrap();
    output.release().unwrap();
    output.release().unwrap();
    assert_eq!(output.held, MouseState::default());
}
