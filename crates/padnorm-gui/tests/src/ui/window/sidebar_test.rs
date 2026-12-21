use padnorm_core::mapping::gamepad::models;

use super::*;

#[test]
fn battery_color_interpolates_hue_for_fill_and_text() {
    let palette = Palette::default();
    for colors in [
        [palette.danger, palette.warning, palette.success],
        [
            palette.danger_text,
            palette.warning_text,
            palette.success_text,
        ],
    ] {
        assert_eq!(battery_color(0, colors), colors[0]);
        assert_eq!(battery_color(50, colors), colors[1]);
        assert_eq!(battery_color(100, colors), colors[2]);

        let orange = battery_color(25, colors);
        assert!(orange.r > orange.g && orange.g > orange.b);
        let yellow_green = battery_color(65, colors);
        assert!(yellow_green.g > yellow_green.r && yellow_green.r > yellow_green.b);
    }
}

#[test]
fn battery_fill_reaches_the_svg_outline() {
    use resvg::tiny_skia;
    use resvg::usvg;

    let size = BATTERY_ICON_SIZE * 2;
    let scale = size as f32 / 24.0;
    let pixel = |coordinate: f32| (coordinate * scale) as u32;
    let mut palette = Palette::default();
    palette.danger = palette.axis;
    palette.warning = palette.curve;
    palette.success = palette.blue;
    let fill_colors = [palette.danger, palette.warning, palette.success];
    assert_eq!(battery_color(0, fill_colors), palette.danger);
    for (percent, expected, right_alpha) in [(50, palette.warning, 0), (100, palette.success, 255)]
    {
        let color = battery_color(percent, fill_colors);
        let source = charged_battery_svg(palette, percent, color);
        let tree = usvg::Tree::from_str(&source, &usvg::Options::default()).unwrap();
        let mut icon = tiny_skia::Pixmap::new(size, size).unwrap();
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(scale, scale),
            &mut icon.as_mut(),
        );
        assert!(
            (pixel(7.0)..=pixel(17.5)).all(|y| icon.pixel(pixel(6.0), y).unwrap().alpha() == 255)
        );
        let fill = icon.pixel(pixel(6.0), pixel(12.0)).unwrap();
        assert_eq!(
            [fill.red(), fill.green(), fill.blue(), fill.alpha()],
            expected.into_rgba8()
        );
        assert_eq!(
            icon.pixel(pixel(15.0), pixel(12.0)).unwrap().alpha(),
            right_alpha
        );
    }
}

#[test]
fn unknown_battery_draws_a_slash_inside_the_outline() {
    use resvg::tiny_skia;
    use resvg::usvg;

    let tree = usvg::Tree::from_data(status::BATTERY_UNKNOWN, &usvg::Options::default()).unwrap();
    let mut icon = tiny_skia::Pixmap::new(24, 24).unwrap();
    resvg::render(&tree, tiny_skia::Transform::identity(), &mut icon.as_mut());
    assert_eq!(icon.pixel(10, 12).unwrap().alpha(), 255);
    assert_eq!(icon.pixel(6, 12).unwrap().alpha(), 0);
    assert_eq!(icon.pixel(2, 12).unwrap().alpha(), 255);
}

fn device(id: &str, name: &str, model: &'static DeviceDefinition) -> DeviceStatus {
    DeviceStatus {
        info: padnorm_core::integrations::output::DeviceInfo {
            id: id.into(),
            arrival: 0,
            can_takeover: true,
            name: name.into(),
            model,
            connection: Connection::Wired,
            capabilities: Default::default(),
        },
        phase: Phase::Released,
        metrics: None,
        battery: Battery::Unknown,
    }
}

#[test]
fn connected_cards_keep_the_same_height_with_or_without_sdl_details() {
    use iced_controls::layout::Size;
    use iced_controls::render::Renderer;
    use iced_controls::render::layout;
    use iced_controls::render::renderer::Headless;
    use iced_controls::render::widget::Tree;
    use padnorm_core::integrations::output::Metrics;

    let runtime = <iced_controls::runtime::executor::Default as iced_controls::runtime::executor::Executor>::new().unwrap();
    let renderer = runtime
        .block_on(Renderer::new(
            theme::Palette::default().font(),
            theme::TEXT_SIZE.into(),
            Some("tiny-skia"),
        ))
        .unwrap();
    let (commands, _received) = mpsc::channel();
    let sidebar = Sidebar::new(
        commands,
        false,
        padnorm_platform::wait::Wake::new().unwrap(),
    );
    let palette = Palette::default();
    let mut expected = None;
    for (model, name) in [
        (
            &models::DUALSENSE_EDGE,
            "DualSense Edge Wireless Controller",
        ),
        (
            &models::DUALSENSE,
            "A very long third-party Bluetooth gamepad model name",
        ),
        (&models::XBOX_360, "Xbox 360 Controller"),
    ] {
        for connection in [Connection::Wired, Connection::Wireless, Connection::Unknown] {
            for battery in [
                Battery::NoBattery,
                Battery::Unknown,
                Battery::Percent(70),
                Battery::Estimated(70),
                Battery::UnknownLevel,
            ] {
                for metrics in [
                    None,
                    Some(Metrics {
                        frequency_hz: Some(1000),
                        mapping_time: Some(Duration::from_micros(25)),
                    }),
                ] {
                    let mut device = device("1", name, model);
                    device.info.connection = connection;
                    device.phase = Phase::Active;
                    device.battery = battery;
                    device.metrics = metrics;
                    let mut card = sidebar.connected_device_card(palette, &device);
                    let mut tree = Tree::new(&card);
                    let node = card.as_widget_mut().layout(
                        &mut tree,
                        &renderer,
                        &layout::Limits::new(Size::ZERO, Size::new(240.0, 200.0)),
                    );
                    let size = node.size();
                    // 上下各 8，标题与开关等高 22，间隔 8，状态行按电池图标保留 16。
                    assert_eq!(size.height, 62.0);
                    assert_eq!(size, *expected.get_or_insert(size));
                }
            }
        }
    }
}

#[test]
fn selection_keeps_same_model_instances_distinct_and_lists_generic_devices() {
    let (commands, received) = mpsc::channel();
    let mut sidebar = Sidebar::new(
        commands,
        false,
        padnorm_platform::wait::Wake::new().unwrap(),
    );
    let edge = &models::DUALSENSE_EDGE;
    let xbox = &models::XBOX_360;
    sidebar.update_devices(
        [
            DeviceUpdate::Inventory(vec![
                device("3", "8BitDo Pro 2", xbox),
                device("2", "Edge One SE control", edge),
                device("1", "edge One Wireless Controller", edge),
            ]),
            DeviceUpdate::Session {
                id: "1".into(),
                phase: Phase::Active,
                metrics: None,
            },
        ]
        .into_iter(),
    );
    assert!(
        sidebar
            .devices
            .iter()
            .map(|device| device.info.id.as_str())
            .eq(["1", "2", "3"])
    );
    assert_eq!(sidebar.selected_device().unwrap().phase, Phase::Active);
    assert_eq!(sidebar.selected_name(), Some("edge One"));
    assert!(
        !sidebar.update_devices(
            [DeviceUpdate::Battery {
                id: "2".into(),
                battery: Battery::Percent(65),
            }]
            .into_iter(),
        )
    );
    assert_eq!(sidebar.selected_device().unwrap().battery, Battery::Unknown);
    assert!(!sidebar.update(Message::SetEnabled("2".into(), true)));
    assert_eq!(sidebar.selected_device().unwrap().info.id, "1");
    sidebar.update(Message::Select(Selection::Device("2".into())));
    assert_eq!(sidebar.selected_device().unwrap().info.id, "2");
    assert_eq!(sidebar.selected_name(), Some("Edge One SE"));
    assert_eq!(
        sidebar.selected_device().unwrap().battery,
        Battery::Percent(65)
    );
    assert_eq!(sidebar.selected_model(), Some(edge));
    assert!(
        matches!(received.try_recv().unwrap(), Command::SetEnabled { id, enabled: true } if id == "2")
    );
    sidebar.update_devices(
        [DeviceUpdate::Inventory(vec![device(
            "3",
            "8BitDo Pro 2",
            xbox,
        )])]
        .into_iter(),
    );
    assert_eq!(sidebar.selected_name(), Some("8BitDo Pro 2"));
    assert_eq!(sidebar.selected_model(), Some(xbox));
    sidebar.update(Message::SetEnabled("3".into(), true));
    assert!(
        matches!(received.try_recv().unwrap(), Command::SetEnabled { id, enabled: true } if id == "3")
    );
}

#[test]
fn reenumeration_matches_the_selected_device_by_platform_path() {
    let (commands, received) = mpsc::channel();
    let mut sidebar = Sidebar::new(
        commands,
        false,
        padnorm_platform::wait::Wake::new().unwrap(),
    );
    let inventory = |id| {
        DeviceUpdate::Inventory(vec![
            device("a", "First", DEVICES[0]),
            device(id, "Second", DEVICES[0]),
        ])
    };
    sidebar.update_devices([inventory("b")].into_iter());
    sidebar.update(Message::Select(Selection::Device("b".into())));
    sidebar.update_devices([inventory("B")].into_iter());
    if cfg!(windows) {
        assert_eq!(sidebar.selected, Some(Selection::Device("B".into())));
        sidebar.update(Message::SetEnabled("b".into(), true));
        assert!(
            matches!(received.try_recv().unwrap(), Command::SetEnabled { id, .. } if id == "B")
        );
    } else {
        assert_eq!(sidebar.selected_name(), Some("First"));
    }
}

#[test]
fn debug_previews_follow_connections() {
    let (commands, _) = mpsc::channel();
    let mut sidebar = Sidebar::new(commands, true, padnorm_platform::wait::Wake::new().unwrap());
    assert_eq!(sidebar.selected_model(), Some(DEVICES[0]));
    assert!(sidebar.previews().map(|model| model.id).eq([
        "dualshock_4",
        "dualsense",
        "dualsense_edge",
        "nintendo_switch_pro",
        "nintendo_switch_2_pro",
        "xbox_360",
        "xbox_one_s",
        "steam_controller",
        "standard_gamepad",
    ]));
    for (id, name) in [
        ("nintendo_switch_pro", "Nintendo Switch Pro"),
        ("nintendo_switch_2_pro", "Nintendo Switch 2 Pro"),
    ] {
        sidebar.update(Message::Select(Selection::Preview(id)));
        assert_eq!(sidebar.selected_model().map(input_name), Some(name));
    }

    let dualsense = padnorm_core::mapping::gamepad::models::find("dualsense").unwrap();
    sidebar.update(Message::Select(Selection::Preview(dualsense.id)));
    sidebar.update_devices(
        [DeviceUpdate::Inventory(vec![device(
            "1",
            "DualSense",
            dualsense,
        )])]
        .into_iter(),
    );
    assert_eq!(sidebar.selected, Some(Selection::Device("1".into())));
    assert!(!sidebar.previews().any(|model| model.id == dualsense.id));
    sidebar.update_devices([DeviceUpdate::Inventory(Vec::new())].into_iter());
    assert_eq!(sidebar.selected, Some(Selection::Preview(dualsense.id)));
}

/// 全局 debug 热加载：同步预览开关，关闭时清除失效预览选区并回退已连接设备。
#[test]
fn debug_hot_reload_syncs_preview_and_clears_stale_selection() {
    let (commands, _) = mpsc::channel();
    let mut sidebar = Sidebar::new(
        commands,
        false,
        padnorm_platform::wait::Wake::new().unwrap(),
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
    let dualsense = padnorm_core::mapping::gamepad::models::find("dualsense").unwrap();
    sidebar.update_devices(
        [DeviceUpdate::Inventory(vec![device(
            "1",
            "DualSense",
            dualsense,
        )])]
        .into_iter(),
    );
    sidebar.set_debug(false);
    assert_eq!(sidebar.selected, Some(Selection::Device("1".into())));
}
