use padnorm_gamepad::discovery::Connection;

use super::*;

#[test]
fn feedback_retries_failures_and_only_renews_active_rumble() {
    let mut channel = FeedbackChannel::default();
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let skip = || panic!("反馈未到重试或续期时间");
    channel.update(1, start, None, || Err(io::ErrorKind::NotConnected.into()));
    channel.update(1, at(99), None, skip);
    channel.update(1, at(100), None, || Ok(()));
    channel.update(1, at(3000), None, skip);
    let renew = Some(Duration::from_secs(2));
    channel.update(2, at(3000), renew, || Ok(()));
    channel.update(2, at(4999), renew, skip);
    channel.update(2, at(5000), renew, || {
        Err(io::ErrorKind::NotConnected.into())
    });
    assert_eq!(channel.next, Some(at(5100)));
    channel.update(0, at(5001), None, || Err(io::ErrorKind::Unsupported.into()));
    channel.update(0, at(6000), None, skip);
}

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
    current.model = &padnorm_gamepad::models::XBOX_ONE_S;
    assert_eq!(first.model.default_output, current.model.default_output);
    assert!(!same_connection(&first, &current));
    current.model = &padnorm_gamepad::models::DUALSENSE_EDGE;
    assert!(!same_connection(&first, &current));
    assert!(!same_connection(&first, &device("b")));
}
