use iced_controls::interaction::Event;
use iced_controls::interaction::Shell;
use iced_controls::interaction::clipboard;
use iced_controls::interaction::keyboard;
use iced_controls::interaction::mouse;
use iced_controls::layout::Point;
use iced_controls::layout::Rectangle;
use iced_controls::layout::Size;
use iced_controls::layout::Vector;
use iced_controls::render::CoreRenderer as _;
use iced_controls::render::Layout;
use iced_controls::render::Renderer;
use iced_controls::render::layout;
use iced_controls::render::renderer;
use iced_controls::render::widget;
use iced_controls::style::Theme;

use super::*;

#[test]
fn plugin_labels_follow_the_supplied_registry_snapshot() {
    let mut declaration: Manifest = serde_saphyr::from_str(
        "id: test\nguid: 829fec6c-e0d6-4ddd-a608-7319b5c163f3\nname: {en: Original}\n\
         buttons: [{id: action, name: {en: Action}}]\n\
         sticks: [{id: axis, name: {en: Stick}}]\n\
         triggers: [{id: pedal, name: {en: Trigger}}]\n",
    )
    .unwrap();
    let mut original = Registry::default();
    original.register(declaration.clone()).unwrap();
    let button = &original.button_targets()[0];
    let stick = &original.sticks()[0];
    let trigger = &original.triggers()[0];
    assert_eq!(
        plugin_label(button.key(), button.declaration(&original)),
        "Original / Action"
    );
    assert_eq!(
        plugin_label(stick.key(), stick.declaration(&original)),
        "Original / Stick"
    );
    assert_eq!(
        plugin_label(trigger.key(), trigger.declaration(&original)),
        "Original / Trigger"
    );

    declaration.name.0.insert("en".into(), "Updated".into());
    let mut updated = Registry::default();
    updated.register(declaration).unwrap();
    assert_eq!(
        plugin_label(button.key(), button.declaration(&updated)),
        "Updated / Action"
    );
    let missing = plugin_label(button.key(), button.declaration(&Registry::default()));
    assert!(missing.contains(&button.key().plugin));
    assert!(missing.contains(&button.key().id));
}

#[test]
#[ignore = "需要 GPU 的保存期间控件连续帧回归"]
fn saving_keeps_property_editor_pixels_and_guards_actions() {
    use iced_controls::render::renderer::Headless;

    #[derive(Default)]
    struct ResetBounds(Option<Rectangle>);

    impl widget::Operation for ResetBounds {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn widget::Operation)) {
            operate(self);
        }

        fn text(&mut self, _: Option<&widget::Id>, bounds: Rectangle, text: &str) {
            if text == message::mapping_reset_stick() {
                self.0 = Some(bounds);
            }
        }
    }

    let palette = theme::Palette::default();
    let runtime = <iced_controls::runtime::executor::Default as iced_controls::runtime::executor::Executor>::new().unwrap();
    let mut renderer = runtime
        .block_on(<Renderer as Headless>::new(
            theme::FONT,
            theme::TEXT_SIZE.into(),
            Some("wgpu"),
        ))
        .unwrap();
    let device = crate::mapping::gamepad::device::models::find("dualsense_edge").unwrap();
    let mut layer = Layer::for_device(device);
    let AxisConfig::Stick(config) = layer.edit_axis(Axis::LeftStick) else {
        unreachable!()
    };
    config.curve = Curve::Custom;
    config.curve_parameters.set_point_count(3);
    let registry = Registry::default();
    let icons = crate::ui::pages::plugin::ButtonIcons::default();
    let physical = Size::new(420_u32, 720_u32);
    let size = Size::new(physical.width as f32, physical.height as f32);
    let viewport = Rectangle::with_size(size);
    let mut tree = widget::Tree::empty();
    let mut before = None;

    for locked in [false, true, false] {
        let mut editor = view(
            Editor {
                device,
                output: device.kind,
                capabilities: device.input_capabilities(),
                selection: Selection::LeftStick,
                profile: &layer,
                layer: 0,
                dirty: true,
            },
            palette,
            locked,
            &registry,
            &icons,
        );
        tree.diff(&editor);
        let node =
            editor
                .as_widget_mut()
                .layout(&mut tree, &renderer, &layout::Limits::new(size, size));
        let layout = Layout::new(&node);
        let mut reset = ResetBounds::default();
        editor
            .as_widget_mut()
            .operate(&mut tree, layout, &renderer, &mut reset);
        let cursor = mouse::Cursor::Available(reset.0.unwrap().center());
        let mut messages = Vec::new();
        editor.as_widget_mut().update(
            &mut tree,
            &Event::Window(iced_controls::runtime::window::Event::RedrawRequested(
                std::time::Instant::now(),
            )),
            layout,
            cursor,
            &renderer,
            &mut clipboard::Null,
            &mut Shell::new(&mut messages),
            &viewport,
        );
        renderer.reset(viewport);
        editor.as_widget().draw(
            &tree,
            &mut renderer,
            &Theme::Dark,
            &renderer::Style::default(),
            layout,
            cursor,
            &viewport,
        );
        let pixels = Headless::screenshot(&mut renderer, physical, 1.0, palette.background);
        let expected = before.get_or_insert_with(|| pixels.clone());
        assert!(pixels == *expected, "保存期间的属性栏画面与原画面不同");

        for event in [
            mouse::Event::ButtonPressed(mouse::Button::Left),
            mouse::Event::ButtonReleased(mouse::Button::Left),
        ] {
            editor.as_widget_mut().update(
                &mut tree,
                &Event::Mouse(event),
                layout,
                cursor,
                &renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut messages),
                &viewport,
            );
        }
        if locked {
            assert!(messages.is_empty());
        } else {
            assert!(matches!(messages.as_slice(), [Message::ResetSelected]));
        }
    }
}

#[test]
#[ignore = "需要GPU的曲线连续帧回归"]
fn wide_curve_preview_displays_each_changed_frame_and_marker() {
    let palette = theme::Palette::default();
    use iced_controls::render::renderer::Headless;

    let runtime = <iced_controls::runtime::executor::Default as iced_controls::runtime::executor::Executor>::new().unwrap();
    let mut renderer = runtime
        .block_on(<Renderer as Headless>::new(
            theme::FONT,
            theme::TEXT_SIZE.into(),
            Some("wgpu"),
        ))
        .unwrap();
    let pixels = Size::new(480_u32, 560_u32);
    let size = Size::new(pixels.width as f32, pixels.height as f32);
    let bounds = Rectangle::with_size(size);
    let mut tree = widget::Tree::empty();
    for (i, y) in [0.24, 0.68, 0.43, 0.21, 0.76, 0.31].into_iter().enumerate() {
        let markers = if i % 2 == 0 {
            vec![(0, [0.5, y])]
        } else {
            vec![]
        };
        let has_marker = !markers.is_empty();
        let mut view = curve::preview::<()>(
            palette,
            curve_labels(),
            vec![[0.0, y], [1.0, y]],
            markers,
            vec![],
            [0.2, 0.8],
            None::<fn(usize, curve::MarkerEdit)>,
        );
        tree.diff(&view);
        let node = view.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, size),
        );
        let layout = Layout::new(&node);
        let plot = layout
            .children()
            .next()
            .unwrap()
            .children()
            .nth(1)
            .unwrap()
            .bounds();
        assert_eq!(plot.width, plot.height);
        renderer.reset(bounds);
        view.as_widget().draw(
            &tree,
            &mut renderer,
            &Theme::Dark,
            &renderer::Style::default(),
            layout,
            mouse::Cursor::Unavailable,
            &bounds,
        );
        let frame = Headless::screenshot(&mut renderer, pixels, 1.0, palette.background);
        let x = plot.center_x() as usize;
        let y = plot.y + 2.5 + (1.0 - y as f32) * (plot.height - 5.0);
        let tint = palette.curve.into_rgba8();
        let is_curve_color = |row: f32| {
            let offset = (row as usize * pixels.width as usize + x) * 4;
            frame[offset..offset + 3]
                .iter()
                .zip(tint)
                .all(|(channel, expected)| channel.abs_diff(expected) <= 3)
        };
        assert!(is_curve_color(y), "第 {i} 帧曲线未立即绘制");
        assert_eq!(
            is_curve_color(y + 1.75),
            has_marker,
            "第 {i} 帧控制点尺寸不符"
        );
    }
}

#[test]
#[ignore = "需要GPU的曲线拖动事件回归"]
fn dragging_curve_marker_crosses_points_and_deletes_only_on_release() {
    let palette = theme::Palette::default();
    let runtime = <iced_controls::runtime::executor::Default as iced_controls::runtime::executor::Executor>::new().unwrap();
    let renderer = runtime
        .block_on(<Renderer as renderer::Headless>::new(
            theme::FONT,
            theme::TEXT_SIZE.into(),
            Some("wgpu"),
        ))
        .unwrap();
    let size = Size::new(400.0, 740.0);
    let viewport = Rectangle::with_size(size);
    let limits = layout::Limits::new(Size::ZERO, size);
    let boundaries = [0.2, 0.8];
    let gain = 0.8;
    let mut kind = Curve::Custom;
    let mut parameters = CurveParameters::default();
    parameters.set_point_count(3);
    let [left, moved, right] = <[usize; 3]>::try_from(parameters.point_ids()).unwrap();
    let preview = |parameters: &CurveParameters| -> Element<'static, Message> {
        let config = StickConfig {
            curve: Curve::Custom,
            curve_parameters: parameters.clone(),
            inner_deadzone: boundaries[0] * 100.0,
            outer_deadzone: boundaries[1] * 100.0,
            sensitivity: gain,
            ..StickConfig::default()
        };
        let (points, markers) = parameters.preview(boundaries, gain, |x| config.response_at(x));
        iced_controls::layout::column![
            curve::preview(
                palette,
                curve_labels(),
                points,
                markers,
                Vec::new(),
                boundaries,
                curve_drag(Curve::Custom, boundaries, gain)
            ),
            curve_fields(palette, Curve::Custom, parameters),
        ]
        .width(Fill)
        .into()
    };
    let mut view = preview(&parameters);
    let mut tree = widget::Tree::new(&view);
    let mut node = view.as_widget_mut().layout(&mut tree, &renderer, &limits);
    let plot = Layout::new(&node)
        .children()
        .next()
        .unwrap()
        .children()
        .next()
        .unwrap()
        .children()
        .nth(1)
        .unwrap()
        .bounds();
    let position = |x, y: f32| {
        Point::new(
            plot.x + 2.5 + x * (plot.width - 5.0),
            plot.y + 2.5 + (1.0 - y) * (plot.height - 5.0),
        ) + Vector::new(2.0, -2.0)
    };
    let event = |kind: mouse::Event,
                 cursor,
                 view: &mut Element<'_, Message>,
                 tree: &mut widget::Tree,
                 node: &layout::Node| {
        let mut messages = Vec::new();
        let mut shell = Shell::new(&mut messages);
        view.as_widget_mut().update(
            tree,
            &Event::Mouse(kind),
            Layout::new(node),
            cursor,
            &renderer,
            &mut clipboard::Null,
            &mut shell,
            &viewport,
        );
        assert!(!shell.is_layout_invalid());
        (shell.is_event_captured(), messages)
    };
    let row_y = |node: &layout::Node, index| {
        Layout::new(node)
            .children()
            .nth(1)
            .unwrap()
            .children()
            .nth(1)
            .unwrap()
            .children()
            .nth(index)
            .unwrap()
            .bounds()
            .y
    };
    let original_row = row_y(&node, 1);
    let press = mouse::Event::ButtonPressed(mouse::Button::Left);
    let release = mouse::Event::ButtonReleased(mouse::Button::Left);
    let start = position(0.5, 0.4);
    let (captured, messages) = event(
        press,
        mouse::Cursor::Available(start),
        &mut view,
        &mut tree,
        &node,
    );
    assert!(captured && messages.is_empty());
    for (target, x) in [
        (position(0.7184, 0.5231), 86.0),
        (position(0.82, 0.5231), 100.0),
    ] {
        let (captured, messages) = event(
            mouse::Event::CursorMoved { position: target },
            mouse::Cursor::Available(target),
            &mut view,
            &mut tree,
            &node,
        );
        assert!(captured);
        let [Message::Curve(edit @ CurveEdit::Point { id, .. })] = messages.as_slice() else {
            panic!("拖动应产生一条曲线编辑消息：{messages:?}");
        };
        assert_eq!(*id, moved);
        edit.apply(&mut kind, &mut parameters);
        assert_eq!(parameters.point_ids(), [left, right, moved]);
        assert_eq!(parameters.points()[2], [x, 65.0]);
        view = preview(&parameters);
        tree.diff(&view);
        node = view.as_widget_mut().layout(&mut tree, &renderer, &limits);
        assert_eq!(row_y(&node, 2), original_row);
    }

    let marker = position(0.8, 0.52);
    assert!(
        event(
            release,
            mouse::Cursor::Available(marker),
            &mut view,
            &mut tree,
            &node
        )
        .1
        .is_empty()
    );
    #[expect(
        clippy::disallowed_methods,
        reason = "等待行内重排动画推进后再核对布局，属单次时序等待而非重试循环"
    )]
    std::thread::sleep(std::time::Duration::from_millis(180));
    let mut messages = Vec::new();
    let mut shell = Shell::new(&mut messages);
    view.as_widget_mut().update(
        &mut tree,
        &Event::Window(iced_controls::runtime::window::Event::RedrawRequested(
            std::time::Instant::now(),
        )),
        Layout::new(&node),
        mouse::Cursor::Available(marker),
        &renderer,
        &mut clipboard::Null,
        &mut shell,
        &viewport,
    );
    assert!(!shell.is_layout_invalid());
    node = view.as_widget_mut().layout(&mut tree, &renderer, &limits);
    assert!(row_y(&node, 2) > original_row);

    let outside = position(1.2, 0.52);
    for release_cursor in [
        mouse::Cursor::Available(marker),
        mouse::Cursor::Levitating(outside),
    ] {
        assert!(
            event(
                press,
                mouse::Cursor::Available(marker),
                &mut view,
                &mut tree,
                &node
            )
            .0
        );
        let (captured, messages) = event(
            mouse::Event::CursorMoved { position: outside },
            mouse::Cursor::Levitating(outside),
            &mut view,
            &mut tree,
            &node,
        );
        assert!(captured && messages.is_empty());
        let (_, messages) = event(release, release_cursor, &mut view, &mut tree, &node);
        if release_cursor.position().is_some() {
            assert!(messages.is_empty());
        } else {
            let [Message::Curve(edit @ CurveEdit::RemovePoint(id))] = messages.as_slice() else {
                panic!("在图外松手才应删除控制点");
            };
            assert_eq!(*id, moved);
            edit.apply(&mut kind, &mut parameters);
            assert_eq!(parameters.point_ids(), [left, right]);
        }
    }
}

#[test]
#[ignore = "需要GPU的无窗口属性栏回归"]
fn axis_sidebar_draws_preset_and_custom_curves() {
    let runtime = <iced_controls::runtime::executor::Default as iced_controls::runtime::executor::Executor>::new().unwrap();
    let mut renderer = runtime
        .block_on(<Renderer as renderer::Headless>::new(
            theme::FONT,
            theme::TEXT_SIZE.into(),
            Some("wgpu"),
        ))
        .unwrap();
    let device = crate::mapping::gamepad::device::models::find("dualsense_edge").unwrap();
    let size = Size::new(400.0, 740.0);
    let bounds = Rectangle::with_size(size);
    let mut profile = Layer::for_device(device);
    let mut tree = widget::Tree::empty();
    let palette = theme::Palette::default();
    for (selection, curve) in [
        (Selection::Button(GamepadButton::South), Curve::Linear),
        (Selection::LeftStick, Curve::Linear),
        (Selection::LeftStick, Curve::Custom),
        (Selection::Button(GamepadButton::LeftTrigger), Curve::Custom),
    ] {
        profile
            .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
            .stick_mut()
            .curve = curve;
        profile
            .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
            .stick_mut()
            .curve_parameters
            .set_point_count(5);
        profile
            .edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
            .trigger_mut()
            .curve = curve;
        let registry = Registry::default();
        let icons = Default::default();
        let mut view = view(
            Editor {
                device,
                output: device.kind,
                capabilities: device.input_capabilities(),
                selection,
                profile: &profile,
                layer: 0,
                dirty: true,
            },
            palette,
            false,
            &registry,
            &icons,
        );
        tree.diff(&view);
        let node =
            view.as_widget_mut()
                .layout(&mut tree, &renderer, &layout::Limits::new(size, size));
        renderer.reset(bounds);
        view.as_widget().draw(
            &tree,
            &mut renderer,
            &Theme::Dark,
            &renderer::Style::default(),
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &bounds,
        );
    }

    let mut editor = curve_fields(palette, Curve::Linear, &CurveParameters::default());
    let mut tree = widget::Tree::new(&editor);
    let limits = layout::Limits::new(Size::ZERO, size);
    let mut node = editor.as_widget_mut().layout(&mut tree, &renderer, &limits);
    let number = Layout::new(&node)
        .children()
        .next()
        .unwrap()
        .children()
        .nth(1)
        .unwrap()
        .bounds();
    let cursor = mouse::Cursor::Available(number.center());
    let pressed = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
    struct TestClipboard;

    impl clipboard::Clipboard for TestClipboard {
        fn read(&self, _: clipboard::Kind) -> Option<String> {
            Some(".75".to_owned())
        }

        fn write(&mut self, _: clipboard::Kind, _: String) {}
    }

    let mut dispatch = |event: Event| {
        let mut messages = Vec::new();
        let mut shell = Shell::new(&mut messages);
        editor.as_widget_mut().update(
            &mut tree,
            &event,
            Layout::new(&node),
            cursor,
            &renderer,
            &mut TestClipboard,
            &mut shell,
            &bounds,
        );
        if shell.is_layout_invalid() {
            node = editor.as_widget_mut().layout(&mut tree, &renderer, &limits);
        }
        let redraw = shell.redraw_request();
        (messages, redraw)
    };
    assert!(dispatch(pressed).0.is_empty());
    let key = |key: keyboard::Key, code, modifiers, text| {
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key: keyboard::key::Physical::Code(code),
            location: keyboard::Location::Standard,
            modifiers,
            text,
            repeat: false,
        })
    };
    let (messages, redraw) = dispatch(key(
        keyboard::Key::Character("3".into()),
        keyboard::key::Code::Digit3,
        keyboard::Modifiers::default(),
        Some("3".into()),
    ));
    assert!(messages.is_empty());
    assert_eq!(
        redraw,
        iced_controls::runtime::window::RedrawRequest::NextFrame
    );

    let modifiers = keyboard::Modifiers::COMMAND;
    dispatch(Event::Keyboard(keyboard::Event::ModifiersChanged(
        modifiers,
    )));
    let (messages, redraw) = dispatch(key(
        keyboard::Key::Character("v".into()),
        keyboard::key::Code::KeyV,
        modifiers,
        None,
    ));
    assert!(messages.is_empty());
    assert_eq!(
        redraw,
        iced_controls::runtime::window::RedrawRequest::NextFrame
    );

    dispatch(Event::Keyboard(keyboard::Event::ModifiersChanged(
        keyboard::Modifiers::default(),
    )));
    let (messages, _) = dispatch(key(
        keyboard::Key::Named(keyboard::key::Named::Enter),
        keyboard::key::Code::Enter,
        keyboard::Modifiers::default(),
        None,
    ));
    assert!(matches!(
        messages.as_slice(),
        [Message::Curve(CurveEdit::Strength(3.75))]
    ));
}
