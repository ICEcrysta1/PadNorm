use super::*;

#[test]
fn device_selection_follows_inventory_and_commands_keep_the_instance() {
    let (commands, received) = mpsc::channel();
    let (_, events) = mpsc::channel();
    let mut sidebar = Sidebar::new(
        commands,
        events,
        false,
        crate::plugins::runtime::Wake::new().unwrap(),
    );
    assert!(sidebar.selected_model().is_none());
    assert_eq!(sidebar.previews().count(), 0);
    let edge = crate::mapping::gamepad::device::models::find("dualsense_edge").unwrap();
    let ds5 = crate::mapping::gamepad::device::models::find("dualsense_5").unwrap();
    let device = |id: &str, model| DeviceStatus {
        id: id.into(),
        arrival: 0,
        model,
        transport: Transport::Usb,
        phase: Phase::Released,
        metrics: None,
    };
    sidebar.update(Message::Status(Status {
        devices: vec![
            device("edge-one", edge),
            device("edge-two", edge),
            device("ds5", ds5),
        ],
        ..Status::default()
    }));
    sidebar.update(Message::Select(Selection::Device("ds5".into())));
    assert_eq!(sidebar.selected_model().unwrap().id, ds5.id);
    sidebar.update(Message::SetEnabled("ds5".into(), true));
    assert!(
        matches!(received.try_recv().unwrap(), Command::SetEnabled { id, enabled: true } if id == "ds5")
    );
    sidebar.wake.clear();
    sidebar.update(Message::SetEnabled("ds5".into(), false));
    assert!(matches!(
        received.try_recv().unwrap(),
        Command::SetEnabled { enabled: false, .. }
    ));
    assert_eq!(
        unsafe {
            windows_sys::Win32::System::Threading::WaitForSingleObject(sidebar.wake.handle(), 0)
        },
        windows_sys::Win32::Foundation::WAIT_OBJECT_0
    );
    sidebar.update(Message::SetEnabled("edge-two".into(), true));
    assert!(
        matches!(received.try_recv().unwrap(), Command::SetEnabled { id, enabled: true } if id == "edge-two")
    );
    assert_eq!(sidebar.selected, Some(Selection::Device("edge-two".into())));
    sidebar.update(Message::Status(Status {
        devices: vec![device("ds5", ds5)],
        ..Status::default()
    }));
    assert_eq!(sidebar.selected_model().unwrap().id, ds5.id);
    sidebar.update(Message::Status(Status::default()));
    assert!(sidebar.selected_model().is_none());
}

#[test]
fn debug_previews_follow_connections_without_sending_device_commands() {
    let (commands, received) = mpsc::channel();
    let (_, events) = mpsc::channel();
    let mut sidebar = Sidebar::new(
        commands,
        events,
        true,
        crate::plugins::runtime::Wake::new().unwrap(),
    );
    assert_eq!(sidebar.selected_model().unwrap().id, DEVICES[0].id);
    assert_eq!(sidebar.previews().count(), DEVICES.len());

    let ds5 = crate::mapping::gamepad::device::models::find("dualsense_5").unwrap();
    sidebar.update(Message::Select(Selection::Preview(ds5.id)));
    sidebar.update(Message::SetEnabled(ds5.id.into(), true));
    assert!(received.try_recv().is_err());
    assert_eq!(sidebar.selected_model().unwrap().id, ds5.id);

    sidebar.update(Message::Status(Status {
        devices: vec![DeviceStatus {
            id: "ds5-instance".into(),
            arrival: 0,
            model: ds5,
            transport: Transport::Bluetooth,
            phase: Phase::Released,
            metrics: None,
        }],
        ..Status::default()
    }));
    assert_eq!(
        sidebar.selected,
        Some(Selection::Device("ds5-instance".into()))
    );
    assert!(!sidebar.previews().any(|model| model.id == ds5.id));
    assert!(received.try_recv().is_err());

    sidebar.update(Message::SetEnabled("ds5-instance".into(), true));
    assert!(matches!(
        received.try_recv().unwrap(),
        Command::SetEnabled { id, enabled: true } if id == "ds5-instance"
    ));
    sidebar.update(Message::Status(Status::default()));
    assert_eq!(sidebar.selected, Some(Selection::Preview(ds5.id)));
    assert_eq!(sidebar.previews().count(), DEVICES.len());
    assert!(received.try_recv().is_err());
}
