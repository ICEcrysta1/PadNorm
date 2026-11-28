use super::*;
use iced::Rectangle;
use iced::Vector;
use iced::advanced::Layout;
use iced::advanced::Shell;
use iced::advanced::clipboard;
use iced::advanced::overlay;
use iced::advanced::renderer;
use iced::keyboard;

#[test]
fn closed_icon_menu_only_builds_the_selected_label_and_icon() {
    let palette = crate::ui::theme::Palette::default();
    use crate::mapping::GamepadButton;
    use crate::ui::pages::button_mapping::selection::button_icon;

    let device = crate::mapping::gamepad::device::models::find("dualsense_edge").unwrap();
    let labels = std::cell::RefCell::new(Vec::new());
    let icons = std::cell::RefCell::new(Vec::new());
    let menu = super::with_icon(
        palette,
        &[GamepadButton::South, GamepadButton::North],
        Some(GamepadButton::North),
        Some(|button| button),
        |button| {
            let label = match button {
                GamepadButton::South => "叉键 / Cross",
                GamepadButton::North => "三角形 / Triangle",
                _ => unreachable!(),
            };
            labels.borrow_mut().push(label);
            label.to_owned()
        },
        |button| {
            icons.borrow_mut().push(button);
            button_icon(palette, button, device).into()
        },
    );
    let mut tree = widget::Tree::new(&menu);
    tree.diff(&menu);
    assert_eq!(*labels.borrow(), ["三角形 / Triangle"]);
    assert_eq!(*icons.borrow(), [GamepadButton::North]);
}

#[test]
#[ignore = "需要GPU的无窗口事件回归"]
fn open_icon_menu_keeps_native_scroll_and_blocks_parent_scroll() {
    let palette = crate::ui::theme::Palette::default();
    #[derive(Default)]
    struct Offset(f32, Rectangle);

    impl widget::Operation for Offset {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn widget::Operation)) {
            operate(self);
        }

        fn scrollable(
            &mut self,
            _id: Option<&widget::Id>,
            bounds: Rectangle,
            _content_bounds: Rectangle,
            translation: Vector,
            _state: &mut dyn widget::operation::Scrollable,
        ) {
            self.0 = translation.y;
            self.1 = bounds;
        }
    }

    let runtime = <iced::executor::Default as iced::executor::Executor>::new().unwrap();
    let renderer = runtime
        .block_on(<Renderer as renderer::Headless>::new(
            theme::FONT,
            theme::TEXT_SIZE.into(),
            Some("wgpu"),
        ))
        .expect("无窗口事件回归需要可用的GPU");
    // 保存期间的下拉框与数值轨道不接受输入，也不能打开菜单。
    let mut readonly: Element<'_, usize> = iced::widget::column![
        super::select(
            palette,
            &[0, 1],
            Some(0),
            None::<fn(i32) -> usize>,
            ToString::to_string,
            [10, 12],
            (theme::TEXT_SIZE, theme::TEXT_LINE_HEIGHT),
        ),
        super::select(
            palette,
            &[0, 1],
            Some(0),
            None::<fn(i32) -> usize>,
            ToString::to_string,
            [7, 10],
            (theme::CAPTION_SIZE, 16.0),
        ),
        crate::ui::controls::slider(
            palette,
            crate::ui::controls::label(palette, "测试滑块"),
            0.0..=100.0,
            50.0,
            1.0,
            "50".into(),
            None::<fn(f32) -> usize>,
        ),
    ]
    .spacing(8)
    .into();
    let mut readonly_tree = widget::Tree::new(&readonly);
    let readonly_bounds = Rectangle::with_size(Size::new(280.0, 120.0));
    let readonly_node = readonly.as_widget_mut().layout(
        &mut readonly_tree,
        &renderer,
        &layout::Limits::new(readonly_bounds.size(), readonly_bounds.size()),
    );
    for cursor in [
        Point::new(30.0, 20.0),
        Point::new(140.0, 67.0),
        Point::new(140.0, 97.0),
    ] {
        for event in [
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Lines { x: 0.0, y: 1.0 },
            }),
        ] {
            let mut messages = Vec::new();
            readonly.as_widget_mut().update(
                &mut readonly_tree,
                &event,
                Layout::new(&readonly_node),
                mouse::Cursor::Available(cursor),
                &renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut messages),
                &readonly_bounds,
            );
            assert!(messages.is_empty());
            assert!(
                readonly
                    .as_widget_mut()
                    .overlay(
                        &mut readonly_tree,
                        Layout::new(&readonly_node),
                        &renderer,
                        &readonly_bounds,
                        Vector::ZERO,
                    )
                    .is_none()
            );
        }
    }
    let make_selector = || {
        super::select(
            palette,
            &[0, 1],
            Some(0),
            Some(|value| value),
            ToString::to_string,
            7,
            (theme::CAPTION_SIZE, 16.0),
        )
    };
    let mut selector = make_selector();
    let mut selector_tree = widget::Tree::new(&selector);
    let selector_viewport = Rectangle::with_size(Size::new(200.0, 400.0));
    let selector_node = selector.as_widget_mut().layout(
        &mut selector_tree,
        &renderer,
        &layout::Limits::new(Size::new(200.0, 0.0), selector_viewport.size()),
    );
    assert_eq!(selector_node.size().height, 30.0);
    let content = Layout::new(&selector_node).children().next().unwrap();
    let arrow = content.children().nth(1).unwrap().bounds();
    assert_eq!(content.bounds().x, 7.0);
    assert_eq!(content.bounds().y, 7.0);
    assert_eq!(selector_node.size().width - arrow.x - arrow.width, 7.0);
    assert_eq!(arrow.center_y(), selector_node.size().height / 2.0);
    assert_eq!(content.children().next().unwrap().bounds().x, 7.0);
    let mut selected = Vec::new();
    for event in [
        mouse::Event::ButtonPressed(mouse::Button::Left),
        mouse::Event::ButtonReleased(mouse::Button::Left),
    ] {
        selector.as_widget_mut().update(
            &mut selector_tree,
            &Event::Mouse(event),
            Layout::new(&selector_node),
            mouse::Cursor::Available(Point::new(50.0, 15.0)),
            &renderer,
            &mut clipboard::Null,
            &mut Shell::new(&mut selected),
            &selector_viewport,
        );
    }
    selector = make_selector();
    selector_tree.diff(&selector);
    {
        let mut overlay = selector
            .as_widget_mut()
            .overlay(
                &mut selector_tree,
                Layout::new(&selector_node),
                &renderer,
                &selector_viewport,
                Vector::ZERO,
            )
            .unwrap();
        let menu = overlay.as_overlay_mut();
        let node = menu.layout(&renderer, selector_viewport.size());
        for event in [
            mouse::Event::ButtonPressed(mouse::Button::Left),
            mouse::Event::ButtonReleased(mouse::Button::Left),
        ] {
            menu.update(
                &Event::Mouse(event),
                Layout::new(&node),
                mouse::Cursor::Available(Point::new(50.0, 76.0)),
                &renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut selected),
            );
        }
    }
    assert_eq!(selected, vec![1]);
    assert!(
        selector
            .as_widget_mut()
            .overlay(
                &mut selector_tree,
                Layout::new(&selector_node),
                &renderer,
                &selector_viewport,
                Vector::ZERO,
            )
            .is_none()
    );
    for (event, captured, expected) in [
        (
            Event::Keyboard(keyboard::Event::ModifiersChanged(
                keyboard::Modifiers::COMMAND,
            )),
            false,
            None,
        ),
        (
            Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Lines { x: 0.0, y: -1.0 },
            }),
            true,
            Some(1),
        ),
        (
            Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Lines { x: 0.0, y: 1.0 },
            }),
            true,
            None,
        ),
        (
            Event::Keyboard(keyboard::Event::ModifiersChanged(
                keyboard::Modifiers::default(),
            )),
            false,
            None,
        ),
    ] {
        let mut messages = Vec::new();
        let mut shell = Shell::new(&mut messages);
        selector.as_widget_mut().update(
            &mut selector_tree,
            &event,
            Layout::new(&selector_node),
            mouse::Cursor::Available(Point::new(50.0, 15.0)),
            &renderer,
            &mut clipboard::Null,
            &mut shell,
            &selector_viewport,
        );
        assert_eq!(shell.is_event_captured(), captured);
        assert_eq!(messages, expected.into_iter().collect::<Vec<_>>());
    }
    let temporary_root = std::env::temp_dir().canonicalize().unwrap();
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = temporary_root.join(format!(
        "padnorm-properties-{}-{unique}",
        std::process::id()
    ));
    let settings = crate::settings::Settings::load_at(&directory.join("settings.yaml")).unwrap();
    let device = crate::mapping::gamepad::device::models::find("dualsense_5").unwrap();
    crate::settings::catalog::load_active(&directory, &settings, device).unwrap();
    let saved = crate::settings::catalog::Snapshot::read(&directory, device).unwrap();
    let page = crate::ui::pages::button_mapping::Page::new(&saved);
    let registry = std::sync::Arc::new(crate::plugins::Registry::default());
    let icons = Default::default();
    let mut properties = page.properties(palette, &saved, false, &registry, &icons);
    let mut properties_tree = widget::Tree::new(&properties);
    let viewport = Rectangle::with_size(Size::new(280.0, 480.0));
    let properties_node = properties.as_widget_mut().layout(
        &mut properties_tree,
        &renderer,
        &layout::Limits::new(viewport.size(), viewport.size()),
    );
    let mut probe = Offset::default();
    properties.as_widget_mut().operate(
        &mut properties_tree,
        Layout::new(&properties_node),
        &renderer,
        &mut probe,
    );
    let editor_bounds = probe.1;
    assert_eq!(editor_bounds.x, 0.0);
    assert_eq!(editor_bounds.width, viewport.width);
    let gutters = [
        Point::new(1.0, editor_bounds.center_y()),
        Point::new(279.0, editor_bounds.center_y()),
    ];
    for cursor in gutters
        .into_iter()
        .chain([Point::new(1.0, viewport.height - 30.0)])
    {
        let before = probe.0;
        properties.as_widget_mut().update(
            &mut properties_tree,
            &Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Pixels { x: 0.0, y: -8.0 },
            }),
            Layout::new(&properties_node),
            mouse::Cursor::Available(cursor),
            &renderer,
            &mut clipboard::Null,
            &mut Shell::new(&mut Vec::new()),
            &viewport,
        );
        properties.as_widget_mut().operate(
            &mut properties_tree,
            Layout::new(&properties_node),
            &renderer,
            &mut probe,
        );
        if editor_bounds.contains(cursor) {
            assert!(probe.0 > before);
        } else {
            assert_eq!(probe.0, before);
        }
    }
    let content: Element<'_, usize> = scrollable(Space::new().width(Fill).height(1000))
        .width(Fill)
        .height(120)
        .into();
    #[expect(
        clippy::disallowed_methods,
        reason = "用固定尺寸的原生触发器单独验证弹层定位"
    )]
    let trigger = button(Space::new().width(200).height(40))
        .padding(0)
        .on_press(());
    let builds = std::cell::Cell::new(0);
    let mut control: Element<'_, usize> = Element::new(Anchored::new(
        trigger,
        || {
            builds.set(builds.get() + 1);
            content
        },
        position,
    ));
    let mut control_tree = widget::Tree::new(&control);
    let trigger_node = control
        .as_widget_mut()
        .layout(
            &mut control_tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(640.0, 480.0)),
        )
        .move_to(Point::new(20.0, 20.0));
    let open_control = |control: &mut Element<'_, usize>, tree: &mut widget::Tree| {
        for event in [
            mouse::Event::ButtonPressed(mouse::Button::Left),
            mouse::Event::ButtonReleased(mouse::Button::Left),
        ] {
            control.as_widget_mut().update(
                tree,
                &Event::Mouse(event),
                Layout::new(&trigger_node),
                mouse::Cursor::Available(trigger_node.bounds().center()),
                &renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut Vec::new()),
                &editor_bounds,
            );
        }
    };
    open_control(&mut control, &mut control_tree);
    assert_eq!(builds.get(), 0);
    let mut menu_overlay = control
        .as_widget_mut()
        .overlay(
            &mut control_tree,
            Layout::new(&trigger_node),
            &renderer,
            &editor_bounds,
            Vector::ZERO,
        )
        .unwrap();
    assert_eq!(builds.get(), 1);
    let menu = menu_overlay.as_overlay_mut();
    let node = menu.layout(&renderer, Size::new(640.0, 480.0));
    let inside = Point::new(100.0, 100.0);
    let parent = Point::new(250.0, editor_bounds.center_y());
    let outside = Point::new(500.0, 300.0);
    let dispatch =
        |menu: &mut dyn overlay::Overlay<usize, Theme, Renderer>, event: &Event, cursor| {
            let mut messages = Vec::new();
            let mut shell = Shell::new(&mut messages);
            menu.update(
                event,
                Layout::new(&node),
                mouse::Cursor::Available(cursor),
                &renderer,
                &mut clipboard::Null,
                &mut shell,
            );
            assert!(shell.is_empty());
            (shell.is_event_captured(), shell.is_layout_invalid())
        };
    let offset = |menu: &mut dyn overlay::Overlay<usize, Theme, Renderer>| {
        let mut offset = Offset::default();
        menu.operate(Layout::new(&node), &renderer, &mut offset);
        offset.0
    };
    let wheel = |delta| Event::Mouse(mouse::Event::WheelScrolled { delta });

    assert!(
        dispatch(
            menu,
            &wheel(mouse::ScrollDelta::Lines { x: 0.0, y: -1.0 }),
            inside,
        )
        .0
    );
    let scrolled = offset(menu);
    assert!(scrolled > 0.0);

    for delta in [
        mouse::ScrollDelta::Lines { x: 0.0, y: -1.0 },
        mouse::ScrollDelta::Pixels { x: 0.0, y: -40.0 },
    ] {
        for cursor in [parent, gutters[0], gutters[1]] {
            assert!(dispatch(menu, &wheel(delta), cursor).0);
        }
        assert!(!dispatch(menu, &wheel(delta), outside).0);
        assert_eq!(offset(menu), scrolled);
    }
    let middle = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Middle));
    assert!(dispatch(menu, &middle, parent).0);
    assert!(!dispatch(menu, &middle, outside).0);
    assert_eq!(offset(menu), scrolled);

    for y in [-10000.0, 10000.0] {
        let event = wheel(mouse::ScrollDelta::Pixels { x: 0.0, y });
        assert!(dispatch(menu, &event, inside).0);
        let edge = offset(menu);
        assert!(dispatch(menu, &event, inside).0);
        assert_eq!(offset(menu), edge);
    }

    drop(menu_overlay);
    for event in [
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(keyboard::key::Named::Escape),
            modified_key: keyboard::Key::Named(keyboard::key::Named::Escape),
            physical_key: keyboard::key::Physical::Code(keyboard::key::Code::Escape),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::default(),
            text: None,
            repeat: false,
        }),
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
    ] {
        open_control(&mut control, &mut control_tree);
        {
            let mut menu_overlay = control
                .as_widget_mut()
                .overlay(
                    &mut control_tree,
                    Layout::new(&trigger_node),
                    &renderer,
                    &editor_bounds,
                    Vector::ZERO,
                )
                .unwrap();
            assert_eq!(
                dispatch(menu_overlay.as_overlay_mut(), &event, parent),
                (true, true)
            );
        }
        assert!(
            control
                .as_widget_mut()
                .overlay(
                    &mut control_tree,
                    Layout::new(&trigger_node),
                    &renderer,
                    &editor_bounds,
                    Vector::ZERO
                )
                .is_none()
        );
    }
    assert_eq!(builds.get(), 1);
    let cleanup = directory.canonicalize().unwrap();
    assert!(cleanup.starts_with(&temporary_root) && cleanup != temporary_root);
    std::fs::remove_dir_all(cleanup).unwrap();
}
