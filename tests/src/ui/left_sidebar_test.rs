use super::*;

fn device(id: &str, name: &str, model: Option<&'static DeviceDefinition>) -> DeviceStatus {
    DeviceStatus {
        info: crate::mapping::gamepad::discovery::DeviceInfo {
            id: id.into(),
            arrival: 0,
            can_takeover: model.is_some(),
            name: name.into(),
            model,
            connection: Connection::Wired,
        },
        phase: Phase::Released,
        metrics: None,
    }
}

#[test]
fn selection_keeps_same_model_instances_distinct_and_lists_generic_devices() {
    let (_, events) = mpsc::channel();
    let (commands, received) = mpsc::channel();
    let mut sidebar = Sidebar::new(
        commands,
        events,
        false,
        crate::plugins::runtime::Wake::new().unwrap(),
    );
    let edge = crate::mapping::gamepad::device::models::find("dualsense_edge");
    sidebar.update(Message::Status(Status {
        devices: vec![
            device("1", "Edge", edge),
            device("2", "Edge", edge),
            device("3", "Generic", None),
        ],
        ..Status::default()
    }));
    sidebar.update(Message::Select(Selection::Device("2".into())));
    assert_eq!(sidebar.selected_device().unwrap().info.id, "2");
    assert_eq!(sidebar.selected_model(), edge);
    sidebar.update(Message::SetEnabled("2".into(), true));
    assert!(
        matches!(received.try_recv().unwrap(), Command::SetEnabled { id, enabled: true } if id == "2")
    );
    sidebar.update(Message::Status(Status {
        devices: vec![device("3", "Generic", None)],
        ..Status::default()
    }));
    assert_eq!(sidebar.selected_device().unwrap().info.name, "Generic");
    assert!(sidebar.selected_model().is_none());
    sidebar.update(Message::SetEnabled("3".into(), true));
    assert!(received.try_recv().is_err());
}

#[test]
fn debug_previews_follow_connections() {
    let (_, events) = mpsc::channel();
    let (commands, _) = mpsc::channel();
    let mut sidebar = Sidebar::new(
        commands,
        events,
        true,
        crate::plugins::runtime::Wake::new().unwrap(),
    );
    assert_eq!(sidebar.selected_model(), Some(DEVICES[0]));

    let ds5 = crate::mapping::gamepad::device::models::find("dualsense_5").unwrap();
    sidebar.update(Message::Select(Selection::Preview(ds5.id)));
    sidebar.update(Message::Status(Status {
        devices: vec![device("1", "DualSense", Some(ds5))],
        ..Status::default()
    }));
    assert_eq!(sidebar.selected, Some(Selection::Device("1".into())));
    assert!(!sidebar.previews().any(|model| model.id == ds5.id));
    sidebar.update(Message::Status(Status::default()));
    assert_eq!(sidebar.selected, Some(Selection::Preview(ds5.id)));
}
