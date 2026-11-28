use super::*;
use crate::mapping::gamepad::device::models::DEVICES;

const SIZES: [Size; 6] = [
    Size::new(560.0, 360.0),
    Size::new(622.0, 380.0),
    Size::new(622.0, 446.0),
    Size::new(720.0, 446.0),
    Size::new(944.0, 446.0),
    Size::new(1280.0, 700.0),
];

#[test]
#[ignore = "需要GPU的无窗口事件回归"]
fn stick_rings_and_touchpad_halves_select_independently() {
    let palette = crate::ui::theme::Palette::default();
    use iced::Event;
    use iced::advanced::Shell;
    use iced::advanced::clipboard;

    let runtime = <iced::executor::Default as iced::executor::Executor>::new().unwrap();
    let renderer = runtime
        .block_on(<Renderer as renderer::Headless>::new(
            theme::FONT,
            theme::TEXT_SIZE.into(),
            Some("wgpu"),
        ))
        .expect("无窗口事件回归需要可用的GPU");
    let mut sensor_tree = Tree::empty();
    let icons = Default::default();
    let changed = Default::default();
    for device in DEVICES {
        let mut diagram = Diagram::new(device);
        let profile = Layer::for_device(device);
        {
            let size = SIZES[0];
            let mut view = diagram.view(
                palette,
                Selection::LeftStick,
                &profile,
                &changed,
                false,
                device.input_capabilities(),
                &icons,
            );
            sensor_tree.diff(&view);
            let node = view.as_widget_mut().layout(
                &mut sensor_tree,
                &renderer,
                &layout::Limits::new(size, size),
            );
            let mut messages = Vec::new();
            view.as_widget_mut().update(
                &mut sensor_tree,
                &Event::Window(iced::window::Event::RedrawRequested(
                    iced::time::Instant::now(),
                )),
                WidgetLayout::new(&node),
                mouse::Cursor::Unavailable,
                &renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut messages),
                &Rectangle::with_size(size),
            );
            let request = Request::for_view(
                size,
                Selection::LeftStick,
                crate::ui::theme::Palette::default(),
            );
            assert!(
                matches!(messages.as_slice(), [Message::DiagramRequested(value)] if **value == request)
            );
        }
        for size in SIZES {
            let request = Request::for_view(
                size,
                Selection::LeftStick,
                crate::ui::theme::Palette::default(),
            );
            let frame = Prepared::build(device, request, diagram.frame.clone()).unwrap();
            let offset = Vector::new(
                (size.width - frame.layout.size.width) / 2.0,
                (size.height - frame.layout.size.height) / 2.0,
            );
            diagram.frame = Some(frame.clone());
            let Layout { image, targets, .. } = frame.layout.as_ref();
            let mut view = diagram.view(
                palette,
                Selection::LeftStick,
                &profile,
                &changed,
                true,
                device.input_capabilities(),
                &icons,
            );
            let mut tree = Tree::new(&view);
            let node =
                view.as_widget_mut()
                    .layout(&mut tree, &renderer, &layout::Limits::new(size, size));
            let viewport = Rectangle::with_size(size);
            let scale = image.width / frame.builtin.geometry.bounds.width;
            for (axis, press) in [
                (Selection::LeftStick, "left_stick_press"),
                (Selection::RightStick, "right_stick_press"),
            ] {
                let pressed = Selection::parse(press).unwrap();
                let inner = targets
                    .iter()
                    .find(|target| target.selection == axis)
                    .unwrap();
                let outer = targets
                    .iter()
                    .find(|target| target.selection == pressed)
                    .unwrap();
                let radius = (inner.shape.as_ref().unwrap().bounds().width
                    + outer.shape.as_ref().unwrap().bounds().width)
                    / 4.0
                    * scale;
                for (point, expected) in [
                    (inner.anchor, axis),
                    (inner.anchor + Vector::new(radius, 0.0), pressed),
                ] {
                    let mut messages = Vec::new();
                    view.as_widget_mut().update(
                        &mut tree,
                        &Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                        WidgetLayout::new(&node),
                        mouse::Cursor::Available(point + offset),
                        &renderer,
                        &mut clipboard::Null,
                        &mut Shell::new(&mut messages),
                        &viewport,
                    );
                    assert!(
                        matches!(messages.as_slice(), [Message::Select(selected)] if *selected == expected),
                        "{} at {size:?}: {point:?} 应选择 {expected:?}，实际为 {messages:?}",
                        device.id
                    );
                }
            }
            for target in targets
                .iter()
                .filter(|target| matches!(target.selection, Selection::Touchpad(_)))
            {
                let mut messages = Vec::new();
                view.as_widget_mut().update(
                    &mut tree,
                    &Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                    WidgetLayout::new(&node),
                    mouse::Cursor::Available(target.anchor + offset),
                    &renderer,
                    &mut clipboard::Null,
                    &mut Shell::new(&mut messages),
                    &viewport,
                );
                assert!(
                    matches!(messages.as_slice(), [Message::Select(selected)] if *selected == target.selection),
                    "{} at {size:?}: 触摸板半区应独立选择 {:?}，实际为 {messages:?}",
                    device.id,
                    target.selection
                );
            }
        }
    }
}

#[test]
fn diagram_displays_completed_sizes_while_resize_requests_keep_arriving() {
    let device = DEVICES[0];
    let palette = Palette::default();
    let mut diagram = Diagram::new(device);
    let request =
        |width, height| Request::for_view(Size::new(width, height), Selection::LeftStick, palette);
    let mut current = request(560.0, 360.0);
    drop(diagram.request(current));
    for (width, height) in [(576.0, 376.0), (592.0, 392.0), (608.0, 408.0)] {
        let next = request(width, height);
        drop(diagram.request(next));
        let prepared = Prepared::build(device, current, diagram.frame.clone()).unwrap();
        drop(diagram.ready(Ok(prepared.clone())));
        assert!(
            diagram
                .frame
                .as_ref()
                .is_some_and(|frame| Arc::ptr_eq(frame, &prepared))
        );
        assert_eq!(diagram.prepare.active().copied(), Some(next));
        current = next;
    }
    let visible = diagram.frame.clone().unwrap();
    drop(diagram.request(visible.request));
    let prepared = Prepared::build(device, current, Some(visible.clone())).unwrap();
    assert_eq!(diagram.ready(Ok(prepared)).units(), 0);
    assert!(Arc::ptr_eq(diagram.frame.as_ref().unwrap(), &visible));
}

#[test]
fn diagram_reuses_prepared_frame_when_only_horizontal_margin_changes() {
    let device = DEVICES[0];
    let palette = Palette::default();
    let request = |width| Request::for_view(Size::new(width, 360.0), Selection::LeftStick, palette);
    let mut diagram = Diagram::new(device);
    let first = request(1200.0);
    drop(diagram.request(first));
    let prepared = Prepared::build(device, first, None).unwrap();
    assert!(prepared.layout.size.width < first.size.width);
    drop(diagram.ready(Ok(prepared.clone())));
    for width in (1208..1304).step_by(8) {
        assert_eq!(diagram.request(request(width as f32)).units(), 0);
        assert!(Arc::ptr_eq(diagram.frame.as_ref().unwrap(), &prepared));
    }
}

#[test]
fn diagram_keeps_only_the_latest_request_and_reuses_its_layout() {
    let device = DEVICES[0];
    let mut diagram = Diagram::new(device);
    let palette = Palette::default();
    let first = Request::for_view(Size::new(560.0, 360.0), Selection::LeftStick, palette);
    let intermediate = Request::for_view(Size::new(575.0, 375.0), Selection::LeftStick, palette);
    let latest = Request::for_view(Size::new(567.0, 367.0), Selection::RightStick, palette);

    let _ = diagram.request(first);
    let _ = diagram.request(intermediate);
    let _ = diagram.request(latest);
    assert_eq!(diagram.prepare.active().copied(), Some(first));
    let first_frame = Prepared::build(device, first, None).unwrap();
    let _ = diagram.ready(Ok(first_frame.clone()));
    assert_eq!(diagram.prepare.active().copied(), Some(latest));

    assert!(diagram.frame.is_none(), "过期结果不进入显示树");
    let latest_frame = Prepared::build(device, latest, Some(first_frame.clone())).unwrap();
    assert!(Arc::ptr_eq(&first_frame.layout, &latest_frame.layout));
    let _ = diagram.ready(Ok(latest_frame));
    let _ = diagram.request(latest);
    assert_eq!(diagram.prepare.active().copied(), None);
}

#[test]
#[ignore = "需要GPU的纹理首帧回归"]
fn every_selected_controller_texture_is_visible_on_its_first_frame() {
    let palette = crate::ui::theme::Palette::default();
    use iced::advanced::renderer::Headless;

    let runtime = <iced::executor::Default as iced::executor::Executor>::new().unwrap();
    let mut renderer = runtime
        .block_on(<Renderer as Headless>::new(
            theme::FONT,
            theme::TEXT_SIZE.into(),
            Some("wgpu"),
        ))
        .unwrap();
    for device in DEVICES {
        let builtin = Builtin::load(device).unwrap();
        let geometry = &builtin.geometry;
        let size = Size::new(
            377.25,
            377.25 * geometry.bounds.height / geometry.bounds.width,
        );
        let bounds = Rectangle::with_size(Size::new(
            size.width + 2.0 * IMAGE_PADDING,
            size.height + 2.0 * IMAGE_PADDING,
        ));
        for dpi in [1.0, 1.25, 1.5, 2.0] {
            for shape in builtin.shapes.iter().flatten() {
                let image = geometry.prepare(palette, size.width, Some(shape));
                let mut view: Element<'_, Message> = image.view(size);
                let mut tree = Tree::new(&view);
                let node = view.as_widget_mut().layout(
                    &mut tree,
                    &renderer,
                    &layout::Limits::new(bounds.size(), bounds.size()),
                );
                renderer.reset(bounds);
                view.as_widget().draw(
                    &tree,
                    &mut renderer,
                    &Theme::Dark,
                    &renderer::Style {
                        text_color: palette.text,
                    },
                    WidgetLayout::new(&node),
                    mouse::Cursor::Unavailable,
                    &bounds,
                );
                let pixels = Headless::screenshot(
                    &mut renderer,
                    Size::new(
                        (bounds.width * dpi).ceil() as u32,
                        (bounds.height * dpi).ceil() as u32,
                    ),
                    dpi,
                    palette.background,
                );
                let visible = pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|pixel| pixel[0] > 180 && pixel[1] > 180 && pixel[2] > 180)
                    .count();
                assert!(
                    visible > 500,
                    "{} DPI={dpi} 切换选区的第一帧不能丢失手柄底图，实际亮色像素{visible}",
                    device.id
                );
            }
        }
    }
}

#[test]
fn embedded_layouts_cover_device_capabilities_without_overlapping_controls() {
    for device in DEVICES {
        let builtin = Builtin::load(device).unwrap();
        for (control, shape) in builtin.definition.controls.iter().zip(&builtin.shapes) {
            if let Some(shape) = shape {
                assert!(
                    shape.contains(Point::from(source_geometry(control, Some(shape)).0)),
                    "{} 的 {:?} 连接点不在对应 SVG 轮廓内",
                    device.id,
                    control.control
                );
            }
        }
        for size in SIZES {
            let (image, targets) = layout(size, &builtin);
            assert!(image.y >= 0.0 && image.y + image.height <= size.height);
            assert_eq!(
                targets.len(),
                device.input_capabilities().buttons().count()
                    + if device.is_xbox() { 2 } else { 3 }
            );
            for (index, target) in targets.iter().enumerate() {
                assert!(
                    target.button.x >= 0.0 && target.button.x + target.button.width <= size.width
                );
                assert!(
                    target.button.y >= 0.0 && target.button.y + target.button.height <= size.height
                );
                for other in &targets[index + 1..] {
                    assert!(target.button.intersection(&other.button).is_none());
                }
            }
        }
    }
}

#[test]
fn external_controls_route_around_face_buttons_without_changing_x_departure() {
    for device in DEVICES {
        let builtin = Builtin::load(device).unwrap();
        for size in SIZES {
            let layout = route_layout(size, &builtin);
            let face_bounds = layout
                .targets
                .iter()
                .filter(|target| target.selection.is_face_button())
                .map(|target| target.source.bounds())
                .reduce(|bounds, other| bounds.union(&other))
                .unwrap();
            for (target, route) in layout.targets.iter().zip(&layout.routes) {
                assert!(
                    route.len() >= 2,
                    "{} at {size:?}",
                    target.selection.label(device)
                );
                if !target.selection.is_face_button() {
                    assert!(
                        route
                            .windows(2)
                            .all(|pair| !Obstacle::Rectangle(face_bounds).hits(pair[0], pair[1])),
                        "{} at {size:?}: 外部引线穿过四主键区域 {route:?}",
                        target.selection.label(device)
                    );
                }
                if device.is_xbox() && target.selection == Selection::Button(GamepadButton::West) {
                    assert_eq!(route[0].x, route[1].x, "{size:?}: X键应先竖直出线");
                }
            }
        }
    }
}

#[test]
fn small_canvases_never_submit_empty_mesh_buffers() {
    let palette = crate::ui::theme::Palette::default();
    for device in DEVICES {
        let builtin = Builtin::load(device).unwrap();
        let mut empty = false;
        for size in [
            Size::new(200.0, 200.0),
            Size::new(120.0, 30.0),
            Size::new(1.0, 1.0),
            Size::new(200.0, 0.0),
            Size::new(0.0, 200.0),
            Size::ZERO,
        ] {
            let layout = route_layout(size, &builtin);
            let cache = link_mesh(
                &layout,
                builtin.selections[0],
                [palette.blue, palette.mapping_line],
            );
            empty |= cache.is_empty();
            for mesh in cache.batch() {
                assert!(!mesh.indices().is_empty(), "{} at {size:?}", device.id);
                let mesh::Mesh::Solid { buffers, .. } = mesh else {
                    panic!("引线只使用纯色网格");
                };
                assert!(!buffers.vertices.is_empty());
            }
        }
        assert!(empty, "{} 的零空间应省略引线网格", device.id);
    }
}

#[test]
fn all_controls_keep_a_route_when_resized() {
    let mut missing = Vec::new();
    for device in DEVICES {
        let builtin = Builtin::load(device).unwrap();
        for size in SIZES {
            let size = Request::for_view(size, Selection::LeftStick, Palette::default())
                .layout_size(&builtin.definition.canvas);
            let layout = route_layout(size, &builtin);
            for (target, route) in layout.targets.iter().zip(&layout.routes) {
                if route.len() < 2 {
                    missing.push((device.id, size, target.selection));
                }
                assert!(
                    route.iter().all(|p| p.x >= 0.0
                        && p.x <= size.width
                        && p.y >= 0.0
                        && p.y <= size.height),
                    "{} at {size:?}: {route:?}",
                    target.selection.label(device)
                );
                if let Some(tail) = route.as_slice().last_chunk::<2>() {
                    let delta = tail[1] - tail[0];
                    let straight = match target.side {
                        Side::Left | Side::Right => delta.y.abs() < 0.001 && delta.x.abs() > 0.001,
                        Side::Top | Side::Bottom => delta.x.abs() < 0.001 && delta.y.abs() > 0.001,
                    };
                    assert!(
                        straight,
                        "{} at {size:?}: 斜线直接抵达按钮 {route:?}",
                        target.selection.label(device)
                    );
                }
                for edge in route.windows(2) {
                    let delta = edge[1] - edge[0];
                    assert!(
                        delta.x.abs() < 0.001
                            || delta.y.abs() < 0.001
                            || (delta.x.abs() - delta.y.abs()).abs() < 0.001,
                        "{} at {size:?}: {route:?}",
                        target.selection.label(device)
                    );
                }
            }
        }
    }
    assert!(missing.is_empty(), "没有可行引线：{missing:?}");
}
