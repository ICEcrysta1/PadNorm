use super::*;
use iced::advanced::{Layout, Renderer as _, Shell, clipboard, layout, renderer, widget};
use iced::{Event, Point, Rectangle, Renderer, Size, Theme, Vector, keyboard, mouse};

#[test]
#[ignore = "需要GPU的曲线连续帧回归"]
fn wide_curve_preview_displays_each_changed_frame_and_marker() {
    use iced::advanced::renderer::Headless;

    let runtime = <iced::executor::Default as iced::executor::Executor>::new().unwrap();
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
        let markers = if i % 2 == 0 { vec![[0.5, y]] } else { vec![] };
        let has_marker = !markers.is_empty();
        let mut view = controls::curve_preview::<()>(
            vec![[0.0, y], [1.0, y]],
            markers,
            vec![],
            [0.2, 0.8],
            [String::new(), String::new()],
            None::<fn(usize, [Option<f64>; 2]) -> Option<()>>,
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
        let frame = Headless::screenshot(&mut renderer, pixels, 1.0, theme::background());
        let x = plot.center_x() as usize;
        let y = plot.y + 2.5 + (1.0 - y as f32) * (plot.height - 5.0);
        let tint = theme::curve().into_rgba8();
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
fn dragging_curve_marker_keeps_grab_across_redraw_and_snaps_to_percent() {
    let runtime = <iced::executor::Default as iced::executor::Executor>::new().unwrap();
    let renderer = runtime
        .block_on(<Renderer as renderer::Headless>::new(
            theme::FONT,
            theme::TEXT_SIZE.into(),
            Some("wgpu"),
        ))
        .unwrap();
    let size = Size::new(400.0, 520.0);
    let viewport = Rectangle::with_size(size);
    let limits = layout::Limits::new(Size::ZERO, size);
    let boundaries = [0.2, 0.8];
    let gain = 0.8;
    let mut kind = Curve::Custom;
    let mut parameters = CurveParameters::default();
    let preview = |parameters: &CurveParameters, busy| {
        let (points, markers) = parameters.preview(boundaries, gain);
        controls::curve_preview(
            points,
            markers,
            Vec::new(),
            boundaries,
            [String::new(), String::new()],
            curve_drag(Curve::Custom, parameters, boundaries, gain, busy),
        )
    };
    let mut view = preview(&parameters, false);
    let mut tree = widget::Tree::new(&view);
    let mut node = view.as_widget_mut().layout(&mut tree, &renderer, &limits);
    let plot = Layout::new(&node)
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
        (shell.is_event_captured(), messages)
    };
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
    for (target, cursor, expected) in [
        (
            position(0.5816, 0.5231),
            mouse::Cursor::Available as fn(Point) -> _,
            [64.0, 65.0],
        ),
        (
            position(1.1, 0.5231),
            mouse::Cursor::Levitating,
            [99.0, 65.0],
        ),
    ] {
        let (captured, messages) = event(
            mouse::Event::CursorMoved { position: target },
            cursor(target),
            &mut view,
            &mut tree,
            &node,
        );
        assert!(captured);
        let [Message::Curve(edit)] = messages.as_slice() else {
            panic!("拖动应产生一条曲线编辑消息：{messages:?}");
        };
        edit.apply(&mut kind, &mut parameters);
        assert_eq!(parameters.points(), &[expected]);
        view = preview(&parameters, false);
        tree.diff(&view);
        node = view.as_widget_mut().layout(&mut tree, &renderer, &limits);
    }
    assert!(
        event(
            release,
            mouse::Cursor::Unavailable,
            &mut view,
            &mut tree,
            &node
        )
        .0
    );
    assert!(
        !event(
            mouse::Event::CursorMoved { position: start },
            mouse::Cursor::Available(start),
            &mut view,
            &mut tree,
            &node
        )
        .0
    );

    view = preview(&parameters, true);
    tree.diff(&view);
    node = view.as_widget_mut().layout(&mut tree, &renderer, &limits);
    let marker = position(0.794, 0.52);
    assert!(
        !event(
            press,
            mouse::Cursor::Available(marker),
            &mut view,
            &mut tree,
            &node
        )
        .0
    );
}

#[test]
#[ignore = "需要GPU的无窗口属性栏回归"]
fn axis_sidebar_draws_preset_and_custom_curves() {
    let runtime = <iced::executor::Default as iced::executor::Executor>::new().unwrap();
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
    for (selection, curve) in [
        (Selection::Button(GamepadButton::South), Curve::Linear),
        (Selection::LeftStick, Curve::Linear),
        (Selection::LeftStick, Curve::Custom),
        (Selection::Button(GamepadButton::LeftTrigger), Curve::Custom),
    ] {
        profile.left_stick_mut().curve = curve;
        profile.left_stick_mut().curve_parameters.set_point_count(5);
        profile.left_trigger_mut().curve = curve;
        let mut view = view(device, selection, &profile, 0, true, false);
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

    let mut editor = curve_fields(Curve::Linear, &CurveParameters::default(), false);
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
    assert_eq!(redraw, iced::window::RedrawRequest::NextFrame);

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
    assert_eq!(redraw, iced::window::RedrawRequest::NextFrame);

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
