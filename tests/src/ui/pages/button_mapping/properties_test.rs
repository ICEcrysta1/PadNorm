use super::*;
use iced::advanced::{Layout, Renderer as _, Shell, clipboard, layout, renderer, widget};
use iced::{Event, Rectangle, Renderer, Size, Theme, keyboard, mouse};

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
