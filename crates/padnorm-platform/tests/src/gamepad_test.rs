use padnorm_gamepad::discovery::Connection;

use super::*;

fn device(id: &str) -> DeviceInfo {
    DeviceInfo {
        id: id.into(),
        arrival: 10,
        model: &padnorm_gamepad::models::XBOX_360,
        name: String::new(),
        connection: Connection::Wired,
        capabilities: Default::default(),
        can_takeover: false,
    }
}

#[test]
fn inventory_reports_changed_errors_and_recovers_without_skipping_a_revision() {
    let mut inventory = Inventory::default();
    // 提前发现的实体可能在 SDL 初始化前拔出，首次空清单也必须覆盖旧快照。
    assert!(inventory.update(0, None, false));
    assert!(!inventory.update(0, None, false));
    assert!(inventory.update(1, None, false));
    assert!(!inventory.update(1, None, false));
    assert!(inventory.update(1, Some("a"), false));
    assert!(!inventory.update(1, Some("a"), false));
    assert!(inventory.update(1, Some("a"), true));
    assert!(inventory.update(1, Some("a"), true));
    assert!(inventory.update(1, Some("a"), false));
    assert!(!inventory.update(1, Some("a"), false));
    assert!(inventory.update(2, Some("a"), true));
    assert_eq!(inventory.revision, Some(1));
    assert!(inventory.update(2, Some("a"), false));
    assert_eq!(inventory.revision, Some(2));
    assert!(inventory.update(2, None, false));
}

#[test]
fn reused_path_or_remapped_layout_cannot_feed_the_previous_session() {
    let first = device("a");
    let mut current = first.clone();
    current.name = "updated".into();
    assert!(same_connection(&first, &current));
    current.arrival += 1;
    assert!(!same_connection(&first, &current));
    current.arrival = first.arrival;
    current.model = &padnorm_gamepad::models::XBOX_ONE;
    assert_eq!(first.model.default_output, current.model.default_output);
    assert!(!same_connection(&first, &current));
    current.model = &padnorm_gamepad::models::DUALSENSE_EDGE;
    assert!(!same_connection(&first, &current));
    assert!(!same_connection(&first, &device("b")));
}
