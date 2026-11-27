use super::*;
use crate::mapping::gamepad::discovery::Connection;
use crate::mapping::gamepad::discovery::DeviceInfo;

fn device(id: &str) -> DeviceInfo {
    DeviceInfo {
        id: id.into(),
        arrival: 10,
        model: None,
        name: String::new(),
        connection: Connection::Wired,
        capabilities: Default::default(),
        can_takeover: false,
    }
}

#[test]
fn steady_topology_and_session_skip_refresh() {
    let mut inventory = Inventory::default();
    inventory.rebuild((1, 1), vec![device("a")]);
    inventory.refreshed_active = Some("a".into());
    assert!(!inventory.needs_refresh((1, 1), false, Some("a"), false));
}

#[test]
fn error_ticks_always_refresh_so_changed_text_reaches_status() {
    let mut inventory = Inventory::default();
    inventory.rebuild((1, 1), vec![device("a")]);
    inventory.refreshed_active = Some("a".into());
    // 拓扑与会话边界不变时错误文本仍可能变化；错误态必须交给状态层按文本去重。
    assert!(inventory.needs_refresh((1, 1), true, Some("a"), false));
}

#[test]
fn recovery_refreshes_while_status_holds_a_discovery_error() {
    let mut inventory = Inventory::default();
    inventory.rebuild((1, 1), vec![device("a")]);
    inventory.refreshed_active = Some("a".into());
    // 短暂 poll 错误不改变拓扑与会话；状态层持有错误期间，恢复轮必须刷新以清除错误。
    assert!(inventory.needs_refresh((1, 1), false, Some("a"), true));
    // 错误清除后回到稳态。
    assert!(!inventory.needs_refresh((1, 1), false, Some("a"), false));
}

#[test]
fn error_does_not_advance_generation_and_recovery_rebuilds() {
    let mut inventory = Inventory::default();
    inventory.rebuild((1, 1), vec![device("a")]);
    // 错误期间热插拔已推进代数，但 Err 分支不重建，代数保持旧值。
    assert!(inventory.needs_refresh((2, 1), true, None, false));
    assert_eq!(inventory.revisions, (1, 1));
    // 恢复成功后仍视为变化，重建新清单而不是把旧缓存交给状态层。
    assert!(inventory.needs_refresh((2, 1), false, None, false));
    inventory.rebuild((2, 1), vec![device("b")]);
    assert!(!inventory.needs_refresh((2, 1), false, None, false));
    assert_eq!(inventory.devices[0].id, "b");
}

#[test]
fn session_boundary_change_refreshes_without_topology_change() {
    let mut inventory = Inventory::default();
    inventory.rebuild((1, 1), vec![device("a")]);
    // 会话接管：边界变化触发刷新，调用方刷新后记录新边界。
    assert!(inventory.needs_refresh((1, 1), false, Some("a"), false));
    inventory.refreshed_active = Some("a".into());
    assert!(!inventory.needs_refresh((1, 1), false, Some("a"), false));
    // 会话释放：边界再次变化。
    assert!(inventory.needs_refresh((1, 1), false, None, false));
}
