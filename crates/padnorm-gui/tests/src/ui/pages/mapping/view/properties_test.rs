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
use iced_controls::render::overlay;
use iced_controls::render::renderer;
use iced_controls::render::widget;
use iced_controls::style::Theme;
use iced_controls::text as control_text;

use super::*;
use crate::ui::app::theme;
use crate::ui::test_helpers::default_snapshot;
use crate::ui::test_helpers::finish_popup_transition;

#[test]
fn ratio_edits_preserve_percent_steps_and_manual_fractions() {
    let field = NumberField::ratio(TriggerConfig::ACTUATION, message::mapping_actuation());
    for step in 0..=100 {
        let ratio = step as f32 * field.step;
        assert_eq!(config_value(ratio, field.scale as f32), step as f32);
    }
    assert_eq!(config_value(0.12625, field.scale as f32), 12.625);
    let trigger = TriggerConfig {
        output_mode: TriggerOutput::Digital,
        ..Default::default()
    };
    let value = (field.parameter.value)(&trigger).unwrap();
    assert_eq!((field.display)(value / field.scale).text, "0.12");
}

#[test]
fn custom_curve_preview_keeps_markers_on_curve_and_samples_short_segments() {
    let mut config = TriggerConfig {
        curve: Curve::Custom,
        inner_deadzone: 25.0,
        outer_deadzone: 75.0,
        ..Default::default()
    };
    let parameters = &mut config.curve_parameters;
    parameters.set_point_count(3);
    let [left, middle, right] = <[usize; 3]>::try_from(parameters.point_ids()).unwrap();
    parameters.set_point(left, [Some(20.0), Some(15.0)], 0.01);
    parameters.set_point(middle, [None, Some(90.0)], 0.01);
    parameters.set_point(right, [Some(80.0), Some(20.0)], 0.01);
    let (samples, markers) = curve_preview(&config.curve_parameters, [0.25, 0.75], 1.0, |x| {
        config.response_at(x)
    });
    assert_eq!(
        markers,
        [
            (left, [0.35, 0.15]),
            (middle, [0.5, 0.9]),
            (right, [0.65, 0.2])
        ]
    );
    assert!(markers.iter().all(|(_, [x, y])| {
        samples
            .iter()
            .any(|[sx, sy]| x == sx && (y - sy).abs() < 1e-12)
    }));

    config
        .curve_parameters
        .set_point(left, [Some(49.5), None], 0.01);
    config.inner_deadzone = 0.0;
    config.outer_deadzone = 100.0;
    let (samples, _) = curve_preview(&config.curve_parameters, [0.0, 1.0], 1.0, |x| {
        config.response_at(x)
    });
    assert!(
        samples
            .iter()
            .filter(|point| (0.495..0.5).contains(&point[0]))
            .count()
            >= 32
    );
}

#[test]
fn plugin_labels_follow_the_supplied_registry_snapshot() {
    let root = std::env::temp_dir().join(format!("padnorm-plugin-labels-{}", std::process::id()));
    let path = root.join("offline/test/manifest.yaml");
    let load = |name: &str| {
        let manifest = format!(
            "id: test\nguid: 829fec6c-e0d6-4ddd-a608-7319b5c163f3\nname: {{en: {name}}}\n\
             buttons: [{{id: action, name: {{en: Action}}}}]\n\
             sticks: [{{id: axis, name: {{en: Stick}}}}]\n\
             triggers: [{{id: pedal, name: {{en: Trigger}}}}]\n"
        );
        fs_kit::save_file(&path, &manifest, fs_kit::WriteMode::Overwrite).unwrap();
        Registry::load(&root).unwrap()
    };
    let original = load("Original");
    let button = &original.button_targets()[0];
    let stick = &original.stick_targets()[0];
    let trigger = &original.trigger_targets()[0];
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

    let updated = load("Updated");
    std::fs::remove_dir_all(root).unwrap();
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
            theme::Palette::default().font(),
            theme::TEXT_SIZE.into(),
            Some("wgpu"),
        ))
        .unwrap();
    let device = padnorm_core::mapping::gamepad::models::find("dualsense_edge").unwrap();
    let mut layer = Layer::default();
    let AxisConfig::Stick(config) = layer.edit_axis(Axis::LeftStick) else {
        unreachable!()
    };
    config.curve = Curve::Custom;
    config.curve_parameters.set_point_count(3);
    let registry = Registry::default();
    let icons = PluginButtonIcons::default();
    let physical = Size::new(420_u32, 720_u32);
    let size = Size::new(physical.width as f32, physical.height as f32);
    let viewport = Rectangle::with_size(size);
    let mut tree = widget::Tree::empty();
    let mut before = None;

    for locked in [false, true, false] {
        let mut editor = view(
            Editor {
                device,
                output: device.default_output,
                capabilities: device.input_capabilities(),
                touchpad_split: Default::default(),
                selection: Selection::LeftStick,
                profile: &layer,
                layer: 0,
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
            theme::Palette::default().font(),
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
        let plot = layout.child(0).bounds();
        assert_eq!(layout.bounds().width, layout.bounds().height);
        assert_eq!(plot, layout.bounds().shrink(8.0));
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
        let matches_pixel = |x: f32, y: f32, color: iced_controls::style::Color| {
            let offset = (y as usize * pixels.width as usize + x as usize) * 4;
            frame[offset..offset + 3]
                .iter()
                .zip(color.into_rgba8())
                .all(|(channel, expected)| channel.abs_diff(expected) <= 3)
        };
        // 控制点出现和消失时，四条网格边都应保持在同一组像素上。
        let x = plot.x + plot.width / 8.0;
        let row = plot.y + plot.height / 8.0;
        for (x, y) in [
            (plot.x, row),
            (plot.x + plot.width - 1.0, row),
            (x, plot.y),
            (x, plot.y + plot.height - 1.0),
        ] {
            assert!(
                matches_pixel(x, y, palette.outline_secondary),
                "第 {i} 帧网格边界偏移"
            );
        }
        let y = plot.y + (1.0 - y as f32) * plot.height;
        let is_curve_color = |row| matches_pixel(plot.center_x(), row, palette.accent);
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
            theme::Palette::default().font(),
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
        let (points, markers) =
            curve_preview(parameters, boundaries, gain, |x| config.response_at(x));
        iced_controls::layout::column![
            curve::preview(
                palette,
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
    let plot = Layout::new(&node).child(0).child(0).bounds();
    let position = |x, y: f32| {
        Point::new(plot.x + x * plot.width, plot.y + (1.0 - y) * plot.height)
            + Vector::new(2.0, -2.0)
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
            theme::Palette::default().font(),
            theme::TEXT_SIZE.into(),
            Some("wgpu"),
        ))
        .unwrap();
    let device = padnorm_core::mapping::gamepad::models::find("dualsense_edge").unwrap();
    let size = Size::new(400.0, 740.0);
    let bounds = Rectangle::with_size(size);
    let mut profile = Layer::default();
    let mut tree = widget::Tree::empty();
    let palette = theme::Palette::default();
    for (selection, curve) in [
        (Selection::Button(GamepadButton::South), Curve::Linear),
        (Selection::Button(GamepadButton::Misc6), Curve::Linear),
        (Selection::LeftStick, Curve::Linear),
        (Selection::LeftStick, Curve::Custom),
        (Selection::Button(GamepadButton::LeftTrigger), Curve::Custom),
    ] {
        let AxisConfig::Stick(stick) = profile.edit_axis(Axis::LeftStick) else {
            panic!("左摇杆应使用摇杆配置");
        };
        stick.curve = curve;
        stick.curve_parameters.set_point_count(5);
        let AxisConfig::Trigger(trigger) = profile.edit_axis(Axis::LeftTrigger) else {
            panic!("左扳机应使用扳机配置");
        };
        trigger.curve = curve;
        let registry = Registry::default();
        let icons = Default::default();
        let mut view = view(
            Editor {
                device,
                output: device.default_output,
                capabilities: InputCapabilities::new(
                    GamepadButton::ALL,
                    Axis::ALL,
                    padnorm_core::mapping::gamepad::models::PLAYSTATION_TOUCHPADS,
                ),
                touchpad_split: Default::default(),
                selection,
                profile: &profile,
                layer: 0,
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
    let number = Layout::new(&node).child(1).bounds();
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

#[test]
fn closed_icon_menu_only_builds_the_selected_label_and_icon() {
    let palette = theme::Palette::default();
    use padnorm_core::mapping::GamepadButton;

    use crate::assets::keys::button_icon;

    let device = padnorm_core::mapping::gamepad::models::find("dualsense_edge").unwrap();
    let labels = std::cell::RefCell::new(Vec::new());
    let icons = std::cell::RefCell::new(Vec::new());
    let menu = select::with_icon(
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
            iced_controls::graphics::Icon::from(button_icon(
                button,
                device,
                palette.mapping_icon_foreground,
            ))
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
    let palette = theme::Palette::default();
    let mut now = std::time::Instant::now();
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

    let runtime = <iced_controls::runtime::executor::Default as iced_controls::runtime::executor::Executor>::new().unwrap();
    let mut renderer = runtime
        .block_on(<Renderer as renderer::Headless>::new(
            theme::Palette::default().font(),
            theme::TEXT_SIZE.into(),
            Some("wgpu"),
        ))
        .expect("无窗口事件回归需要可用的GPU");
    // 保存期间的下拉框与数值轨道不接受输入，也不能打开菜单。
    let mut readonly: Element<'_, usize> = iced_controls::layout::column![
        select::view(
            palette,
            &[0, 1],
            Some(0),
            None::<fn(i32) -> usize>,
            ToString::to_string,
        ),
        select::view(
            palette,
            &[0, 1],
            Some(0),
            None::<fn(i32) -> usize>,
            ToString::to_string,
        ),
        slider::view(
            palette,
            control_text::label(palette, "测试滑块"),
            0.0..=100.0,
            50.0,
            1.0,
            slider::Display {
                text: "50".into(),
                width_sample: "100".into()
            },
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
    use iced_controls::render::renderer::Headless;
    use padnorm_core::mapping::GamepadButton;

    let device = padnorm_core::mapping::gamepad::models::find("dualsense_edge").unwrap();
    let make_selector = || {
        select::with_icon(
            palette,
            &[0, 1],
            Some(0),
            Some(|value| value),
            ToString::to_string,
            |_| {
                crate::assets::keys::button_icon(
                    GamepadButton::South,
                    device,
                    palette.mapping_icon_foreground,
                )
                .into()
            },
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
    assert_eq!(selector_node.size().height, 32.0);
    let content = Layout::new(&selector_node).children().next().unwrap();
    let arrow = content.children().last().unwrap().bounds();
    assert_eq!(arrow.size(), Size::new(16.0, 16.0));
    assert_eq!(content.bounds().x, 8.0);
    assert_eq!(content.bounds().y, 8.0);
    assert_eq!(selector_node.size().width - arrow.x - arrow.width, 8.0);
    assert_eq!(arrow.center_y(), selector_node.size().height / 2.0);
    assert_eq!(content.child(0).bounds().x, 8.0);
    assert_eq!(content.child(1).bounds().x, 32.0);
    // 叉键应占满 16px 图标槽，跟随文字提亮，右侧箭头保持次级色。
    for (cursor, ink, fill) in [
        (
            mouse::Cursor::Unavailable,
            palette.foreground_secondary,
            palette.panel,
        ),
        (
            mouse::Cursor::Available(Point::new(50.0, 15.0)),
            palette.foreground,
            palette.control,
        ),
    ] {
        renderer.reset(selector_viewport);
        selector.as_widget().draw(
            &selector_tree,
            &mut renderer,
            &Theme::Dark,
            &renderer::Style::default(),
            Layout::new(&selector_node),
            cursor,
            &selector_viewport,
        );
        let pixels = Headless::screenshot(&mut renderer, Size::new(200, 400), 1.0, palette.panel);
        let pixels = pixels.as_chunks::<4>().0;
        assert_eq!(pixels[16 * 200 + 100], fill.into_rgba8());
        for x in [8, 23] {
            let actual = pixels[16 * 200 + x];
            assert!(
                actual[0].abs_diff(ink.into_rgba8()[0]) < 12,
                "{actual:?} {ink:?}"
            );
        }
        assert!(
            pixels[8 * 200..24 * 200]
                .chunks(200)
                .flat_map(|row| &row[176..192])
                .all(|pixel| pixel[0] <= palette.foreground_secondary.into_rgba8()[0] + 1)
        );
    }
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
        finish_popup_transition(menu, &renderer, selector_viewport.size(), &mut now);
        let node = menu.layout(&renderer, selector_viewport.size());
        let rows = Layout::new(&node).child(0).child(0);
        let first = rows.child(0).bounds();
        let second = rows.child(1).bounds();
        assert!((second.y - first.y - first.height - 4.0).abs() < 0.01);
        for event in [
            mouse::Event::ButtonPressed(mouse::Button::Left),
            mouse::Event::ButtonReleased(mouse::Button::Left),
        ] {
            menu.update(
                &Event::Mouse(event),
                Layout::new(&node),
                mouse::Cursor::Available(second.center()),
                &renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut selected),
            );
        }
        finish_popup_transition(menu, &renderer, selector_viewport.size(), &mut now);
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
    let device = padnorm_core::mapping::gamepad::models::find("dualsense").unwrap();
    let saved = default_snapshot(&directory, device);
    let page = Page::new(
        &saved,
        padnorm_core::integrations::output::Output::new(|_| {}),
    );
    let registry = padnorm_core::plugins::Registry::default();
    let icons = Default::default();
    let mut properties = page.properties(palette, false, &registry, &icons);
    let mut properties_tree = widget::Tree::new(&properties);
    // 确保属性内容超过视口，两侧留白都能触发滚动。
    let viewport = Rectangle::with_size(Size::new(280.0, 220.0));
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
    assert_eq!(editor_bounds.y, 6.0);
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
    let options = (0_usize..64).collect::<Vec<_>>();
    let builds = std::cell::Cell::new(0);
    let mut control = select::view(
        palette,
        &options,
        None,
        Some(std::convert::identity),
        |option| {
            builds.set(builds.get() + 1);
            option.to_string()
        },
    );
    let mut control_tree = widget::Tree::new(&control);
    let trigger_node = control
        .as_widget_mut()
        .layout(
            &mut control_tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(200.0, 480.0)),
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
    assert_eq!(builds.get(), options.len());
    let menu = menu_overlay.as_overlay_mut();
    finish_popup_transition(menu, &renderer, Size::new(640.0, 480.0), &mut now);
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
            let menu = menu_overlay.as_overlay_mut();
            finish_popup_transition(menu, &renderer, Size::new(640.0, 480.0), &mut now);
            assert_eq!(dispatch(menu, &event, parent), (true, true));
            finish_popup_transition(menu, &renderer, Size::new(640.0, 480.0), &mut now);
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
    assert_eq!(builds.get(), options.len());
    let cleanup = directory.canonicalize().unwrap();
    assert!(cleanup.starts_with(&temporary_root) && cleanup != temporary_root);
    std::fs::remove_dir_all(cleanup).unwrap();
}
