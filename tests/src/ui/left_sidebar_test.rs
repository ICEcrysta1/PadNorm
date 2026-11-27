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
            capabilities: Default::default(),
        },
        phase: Phase::Released,
        metrics: None,
    }
}

#[test]
fn selection_keeps_same_model_instances_distinct_and_lists_generic_devices() {
    let (_, events) = tokio::sync::mpsc::unbounded_channel();
    let (commands, received) = mpsc::channel();
    let mut sidebar = Sidebar::new(
        commands,
        events,
        false,
        crate::plugins::runtime::Wake::new().unwrap(),
    );
    let edge = crate::mapping::gamepad::device::models::find("dualsense_edge");
    sidebar.update_devices(
        [
            DeviceUpdate::Inventory(vec![
                device("1", "Edge", edge),
                device("2", "Edge", edge),
                device("3", "Generic", None),
            ]),
            DeviceUpdate::Session {
                id: "1".into(),
                phase: Phase::Active,
                metrics: None,
            },
        ]
        .into_iter(),
    );
    assert_eq!(sidebar.selected_device().unwrap().phase, Phase::Active);
    sidebar.update(Message::Select(Selection::Device("2".into())));
    assert_eq!(sidebar.selected_device().unwrap().info.id, "2");
    assert_eq!(sidebar.selected_model(), edge);
    sidebar.update(Message::SetEnabled("2".into(), true));
    assert!(
        matches!(received.try_recv().unwrap(), Command::SetEnabled { id, enabled: true } if id == "2")
    );
    sidebar
        .update_devices([DeviceUpdate::Inventory(vec![device("3", "Generic", None)])].into_iter());
    assert_eq!(sidebar.selected_device().unwrap().info.name, "Generic");
    assert!(sidebar.selected_model().is_none());
    sidebar.update(Message::SetEnabled("3".into(), true));
    assert!(received.try_recv().is_err());
}

#[test]
fn debug_previews_follow_connections() {
    let (_, events) = tokio::sync::mpsc::unbounded_channel();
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
    sidebar.update_devices(
        [DeviceUpdate::Inventory(vec![device(
            "1",
            "DualSense",
            Some(ds5),
        )])]
        .into_iter(),
    );
    assert_eq!(sidebar.selected, Some(Selection::Device("1".into())));
    assert!(!sidebar.previews().any(|model| model.id == ds5.id));
    sidebar.update_devices([DeviceUpdate::Inventory(Vec::new())].into_iter());
    assert_eq!(sidebar.selected, Some(Selection::Preview(ds5.id)));
}

/// 全局 debug 热加载：同步预览开关，关闭时清除失效预览选区并回退已连接设备。
#[test]
fn debug_hot_reload_syncs_preview_and_clears_stale_selection() {
    let (_, events) = tokio::sync::mpsc::unbounded_channel();
    let (commands, _) = mpsc::channel();
    let mut sidebar = Sidebar::new(
        commands,
        events,
        false,
        crate::plugins::runtime::Wake::new().unwrap(),
    );
    assert!(sidebar.selected_model().is_none());
    assert_eq!(sidebar.previews().count(), 0);

    // 外部开启 debug：预览可用并可选中。
    sidebar.set_debug(true);
    assert!(sidebar.previews().any(|model| model.id == DEVICES[0].id));
    sidebar.update(Message::Select(Selection::Preview(DEVICES[0].id)));
    assert_eq!(sidebar.selected_model(), Some(DEVICES[0]));

    // 外部关闭 debug：预览选区失效，无已连接设备时清空。
    sidebar.set_debug(false);
    assert_eq!(sidebar.previews().count(), 0);
    assert!(sidebar.selected.is_none());

    // 有已连接设备时关闭 debug：预览选区回退到首个设备。
    sidebar.set_debug(true);
    sidebar.update(Message::Select(Selection::Preview(DEVICES[0].id)));
    let ds5 = crate::mapping::gamepad::device::models::find("dualsense_5").unwrap();
    sidebar.update_devices(
        [DeviceUpdate::Inventory(vec![device(
            "1",
            "DualSense",
            Some(ds5),
        )])]
        .into_iter(),
    );
    sidebar.set_debug(false);
    assert_eq!(sidebar.selected, Some(Selection::Device("1".into())));
}
