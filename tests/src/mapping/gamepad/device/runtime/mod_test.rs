use super::*;
use crate::mapping::gamepad::discovery::{Connection, DeviceInfo};

fn device(id: &str) -> DeviceInfo {
    DeviceInfo {
        id: id.into(),
        arrival: 10,
        model: None,
        name: String::new(),
        connection: Connection::Wired,
        can_takeover: false,
    }
}

#[test]
fn steady_topology_and_session_skip_refresh() {
    let mut inventory = Inventory::default();
    inventory.rebuild((1, 1), vec![device("a")]);
    inventory.refreshed_active = Some("a".into());
    assert!(!inventory.needs_refresh((1, 1), false, Some("a")));
}

#[test]
fn error_ticks_always_refresh_so_changed_text_reaches_status() {
    let mut inventory = Inventory::default();
    inventory.rebuild((1, 1), vec![device("a")]);
    inventory.refreshed_active = Some("a".into());
    // 拓扑与会话边界不变时错误文本仍可能变化；错误态必须交给状态层按文本去重。
    assert!(inventory.needs_refresh((1, 1), true, Some("a")));
}

#[test]
fn error_does_not_advance_generation_and_recovery_rebuilds() {
    let mut inventory = Inventory::default();
    inventory.rebuild((1, 1), vec![device("a")]);
    // 错误期间热插拔已推进代数，但 Err 分支不重建，代数保持旧值。
    assert!(inventory.needs_refresh((2, 1), true, None));
    assert_eq!(inventory.revisions, (1, 1));
    // 恢复成功后仍视为变化，重建新清单而不是把旧缓存交给状态层。
    assert!(inventory.needs_refresh((2, 1), false, None));
    inventory.rebuild((2, 1), vec![device("b")]);
    assert!(!inventory.needs_refresh((2, 1), false, None));
    assert_eq!(inventory.devices[0].id, "b");
}

#[test]
fn session_boundary_change_refreshes_without_topology_change() {
    let mut inventory = Inventory::default();
    inventory.rebuild((1, 1), vec![device("a")]);
    // 会话接管：边界变化触发刷新，调用方刷新后记录新边界。
    assert!(inventory.needs_refresh((1, 1), false, Some("a")));
    inventory.refreshed_active = Some("a".into());
    assert!(!inventory.needs_refresh((1, 1), false, Some("a")));
    // 会话释放：边界再次变化。
    assert!(inventory.needs_refresh((1, 1), false, None));
}
