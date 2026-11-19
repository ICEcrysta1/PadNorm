use super::*;

fn device(id: u32, name: &str, model: Option<&'static DeviceDefinition>) -> DeviceStatus {
    DeviceStatus {
        id,
        name: name.into(),
        model,
        connection: Connection::Wired,
        input: Default::default(),
    }
}

#[test]
fn selection_keeps_same_model_instances_distinct_and_lists_generic_devices() {
    let (_, events) = mpsc::channel();
    let mut sidebar = Sidebar::new(events, false);
    let edge = crate::mapping::gamepad::device::models::find("dualsense_edge");
    sidebar.update(Message::Status(Status {
        devices: vec![
            device(1, "Edge", edge),
            device(2, "Edge", edge),
            device(3, "Generic", None),
        ],
        ..Status::default()
    }));
    sidebar.update(Message::Select(Selection::Device(2)));
    assert_eq!(sidebar.selected_device().unwrap().id, 2);
    assert_eq!(sidebar.selected_model(), edge);
    sidebar.update(Message::Status(Status {
        devices: vec![device(3, "Generic", None)],
        ..Status::default()
    }));
    assert_eq!(sidebar.selected_device().unwrap().name, "Generic");
    assert!(sidebar.selected_model().is_none());
}

#[test]
fn debug_previews_follow_connections() {
    let (_, events) = mpsc::channel();
    let mut sidebar = Sidebar::new(events, true);
    assert_eq!(sidebar.selected_model(), Some(DEVICES[0]));

    let ds5 = crate::mapping::gamepad::device::models::find("dualsense_5").unwrap();
    sidebar.update(Message::Select(Selection::Preview(ds5.id)));
    sidebar.update(Message::Status(Status {
        devices: vec![device(1, "DualSense", Some(ds5))],
        ..Status::default()
    }));
    assert_eq!(sidebar.selected, Some(Selection::Device(1)));
    assert!(!sidebar.previews().any(|model| model.id == ds5.id));
    sidebar.update(Message::Status(Status::default()));
    assert_eq!(sidebar.selected, Some(Selection::Preview(ds5.id)));
}
