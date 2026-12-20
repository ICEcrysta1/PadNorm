use iced_controls::graphics::HorizontalHalf;
use padnorm_core::mapping::gamepad::models::DEVICES;

use super::super::icons::button_model;
use super::*;

const SIZES: [Size; 6] = [
    Size::new(560.0, 360.0),
    Size::new(622.0, 380.0),
    Size::new(622.0, 446.0),
    Size::new(720.0, 446.0),
    Size::new(944.0, 446.0),
    Size::new(1280.0, 700.0),
];

fn layouts() -> impl Iterator<Item = (&'static DeviceDefinition, Touchpads<bool>)> {
    DEVICES.iter().flat_map(|&device| {
        (0..1 << device.touchpads.len()).map(move |bits| {
            (
                device,
                Touchpads {
                    first: bits & 1 != 0,
                    second: bits & 2 != 0,
                },
            )
        })
    })
}

fn assert_button_arrival(target: &Target, route: &[Point]) {
    let &[from, end] = route.last_chunk().unwrap();
    let step = end - from;
    let offset = end - target.link_end();
    let (advance, lateral, edge_offset, slide, edge_length) = match target.side {
        Side::Left => (-step.x, step.y, offset.x, offset.y, target.button.height),
        Side::Right => (step.x, step.y, offset.x, offset.y, target.button.height),
        Side::Top => (-step.y, step.x, offset.y, offset.x, target.button.width),
        Side::Bottom => (step.y, step.x, offset.y, offset.x, target.button.width),
    };
    let diagonal = (advance - lateral.abs()).abs() < 0.001;
    assert!(
        advance > 0.0 && (lateral.abs() < 0.001 || diagonal),
        "{route:?}"
    );
    assert!(edge_offset.abs() < 0.001, "{route:?}");
    assert!(
        slide.abs()
            <= if diagonal {
                edge_length / 4.0 + 0.001
            } else {
                0.001
            },
        "{route:?}"
    );
}

#[test]
fn common_button_names_and_family_keycaps() {
    use GamepadButton::*;
    use OutputKind::*;
    use padnorm_i18n::message::*;

    use crate::assets::keys::button_label;

    for (model, south, guide) in [
        (DualSenseEdge, gamepad_button_cross(), gamepad_button_ps()),
        (Xbox360, gamepad_button_a(), gamepad_button_xbox()),
        (
            NintendoSwitch2Pro,
            gamepad_button_b(),
            gamepad_button_home(),
        ),
    ] {
        assert_eq!(
            button_label(LeftShoulder, model.model()),
            gamepad_left_shoulder()
        );
        assert_eq!(
            button_label(LeftTrigger, model.model()),
            gamepad_left_trigger()
        );
        assert_eq!(button_label(South, model.model()), south);
        assert_eq!(button_label(Guide, model.model()), guide);
    }
    assert_eq!(
        button_label(RightPaddle2, DualSenseEdge.model()),
        gamepad_right_fn()
    );
    assert_eq!(
        button_label(RightPaddle2, Xbox360.model()),
        gamepad_right_paddle2()
    );
}

#[test]
fn edge_to_ds4_keeps_only_unavailable_targets_in_the_input_model() {
    use GamepadButton::*;
    use OutputKind::*;
    use iced_controls::graphics::Icon;

    use crate::assets::keys::button_icon;

    let device = &models::DUALSENSE_EDGE;
    let palette = Palette::default();
    let icons = Default::default();
    for &button in device.input_buttons {
        let expected = match button {
            Misc1 | LeftPaddle1 | RightPaddle1 | LeftPaddle2 | RightPaddle2 => DualSenseEdge,
            _ => DualShock4,
        };
        assert_eq!(button_model(button, DualShock4, device), expected.model());
        let Icon::Svg(icon) = target_icon(palette, &button.into(), DualShock4, device, &icons)
        else {
            panic!("手柄目标使用内置 SVG 图标");
        };
        assert_eq!(
            icon.id(),
            button_icon(button, expected.model(), palette.mapping_icon_foreground).id(),
            "{button:?}"
        );
    }
}

#[test]
fn mapped_button_icons_follow_output_and_keep_unavailable_buttons() {
    use GamepadButton::*;
    use OutputKind::*;
    use iced_controls::graphics::Icon;
    use padnorm_core::mapping::TouchpadSide;

    use crate::assets::keys::recolor_icon;
    use crate::assets::navigation;

    macro_rules! asset {
        ($path:literal) => {
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/src/ui/assets/keys/",
                $path,
                ".svg"
            ))
        };
    }

    let palette = Palette::default();
    let icons = Default::default();
    let expected_id = |svg| recolor_icon(svg, palette.mapping_icon_foreground).id();
    for (button, output, expected) in [
        (
            South,
            DualSenseEdge,
            asset!("PlayStation Series/Vector/playstation_button_cross"),
        ),
        (
            South,
            models::STANDARD_GAMEPAD.default_output,
            asset!("Xbox Series/Vector/xbox_button_a"),
        ),
        (
            South,
            NintendoSwitch2Pro,
            asset!("Nintendo Switch 2/Vector/switch_button_b"),
        ),
        (
            East,
            NintendoSwitch2Pro,
            asset!("Nintendo Switch 2/Vector/switch_button_a"),
        ),
        (
            West,
            NintendoSwitch2Pro,
            asset!("Nintendo Switch 2/Vector/switch_button_y"),
        ),
        (
            North,
            NintendoSwitch2Pro,
            asset!("Nintendo Switch 2/Vector/switch_button_x"),
        ),
        (
            LeftTrigger,
            NintendoSwitch2Pro,
            asset!("Nintendo Switch 2/Vector/switch_button_zl"),
        ),
        (
            LeftStick,
            NintendoSwitch2Pro,
            asset!("Nintendo Switch 2/Vector/switch_stick_side_l"),
        ),
        (
            RightStick,
            NintendoSwitch2Pro,
            asset!("Nintendo Switch 2/Vector/switch_stick_side_r"),
        ),
        (
            Guide,
            NintendoSwitch2Pro,
            asset!("Nintendo Switch 2/Vector/switch_button_home"),
        ),
        (
            Misc1,
            NintendoSwitch2Pro,
            asset!("Nintendo Switch 2/Vector/switch_button_sync"),
        ),
        (
            Misc2,
            NintendoSwitch2Pro,
            asset!("Nintendo Switch 2/Vector/switch_button_c"),
        ),
        (
            LeftPaddle1,
            NintendoSwitch2Pro,
            asset!("Nintendo Switch 2/Vector/switch_button_gl"),
        ),
        (
            RightPaddle1,
            NintendoSwitch2Pro,
            asset!("Nintendo Switch 2/Vector/switch_button_gr"),
        ),
        (
            Misc1,
            DualSense,
            asset!("PlayStation Series/Vector/playstation5_button_mute"),
        ),
        (Misc2, DualSense, navigation::GAMEPAD),
        (Misc2, Xbox360, navigation::GAMEPAD),
        (
            South,
            DualShock4,
            asset!("PlayStation Series/Vector/playstation_button_cross"),
        ),
        (
            Back,
            DualShock4,
            asset!("PlayStation Series/Vector/playstation4_button_share"),
        ),
        (
            Start,
            DualShock4,
            asset!("PlayStation Series/Vector/playstation4_button_options"),
        ),
        (
            Touchpad,
            DualShock4,
            asset!("PlayStation Series/Vector/playstation4_touchpad_press"),
        ),
        (Touchpad, Xbox360, navigation::GAMEPAD),
        (
            LeftPaddle1,
            Xbox360,
            asset!("Xbox Series/Vector/xbox_elite_paddle_top_left"),
        ),
        (
            RightPaddle1,
            Xbox360,
            asset!("Xbox Series/Vector/xbox_elite_paddle_top_right"),
        ),
        (
            LeftPaddle2,
            Xbox360,
            asset!("Xbox Series/Vector/xbox_elite_paddle_bottom_left"),
        ),
        (
            RightPaddle2,
            Xbox360,
            asset!("Xbox Series/Vector/xbox_elite_paddle_bottom_right"),
        ),
        (
            LeftPaddle1,
            DualSenseEdge,
            asset!("PlayStation Series/Vector/playstation5_elite_lb"),
        ),
        (
            RightPaddle2,
            DualSenseEdge,
            asset!("PlayStation Series/Vector/playstation5_elite_fn_r"),
        ),
    ] {
        let Icon::Svg(icon) = target_icon(
            palette,
            &button.into(),
            output,
            &models::STANDARD_GAMEPAD,
            &icons,
        ) else {
            panic!("手柄目标使用内置 SVG 图标");
        };
        assert_eq!(icon.id(), expected_id(expected), "{output:?} {button:?}");
    }
    for (button, expected) in [
        (South, asset!("Steam Controller/Vector/steamdeck_button_a")),
        (East, asset!("Steam Controller/Vector/steamdeck_button_b")),
        (West, asset!("Steam Controller/Vector/steamdeck_button_x")),
        (North, asset!("Steam Controller/Vector/steamdeck_button_y")),
        (
            Guide,
            asset!("Steam Controller/Vector/steamdeck_button_guide"),
        ),
        (
            RightPaddle2,
            asset!("Steam Controller/Vector/steamdeck_button_r5"),
        ),
    ] {
        let device = &models::STEAM_CONTROLLER;
        assert_eq!(button_model(button, Xbox360, device), device);
        let Icon::Svg(icon) = target_icon(palette, &button.into(), Xbox360, device, &icons) else {
            panic!()
        };
        assert_eq!(icon.id(), expected_id(expected));
    }
    for (selection, output, expected) in [
        (
            Selection::LeftStick,
            NintendoSwitch2Pro,
            asset!("Nintendo Switch 2/Vector/switch_stick_top_l"),
        ),
        (
            Selection::RightStick,
            NintendoSwitch2Pro,
            asset!("Nintendo Switch 2/Vector/switch_stick_top_r"),
        ),
        (
            Selection::Touchpad(
                padnorm_core::mapping::TouchpadId::First.region(TouchpadSide::Left),
            ),
            DualShock4,
            asset!("PlayStation Series/Vector/playstation4_touchpad_press_left"),
        ),
        (
            Selection::Touchpad(
                padnorm_core::mapping::TouchpadId::First.region(TouchpadSide::Right),
            ),
            DualShock4,
            asset!("PlayStation Series/Vector/playstation4_touchpad_press_right"),
        ),
        (
            Selection::Touchpad(
                padnorm_core::mapping::TouchpadId::First.region(TouchpadSide::Whole),
            ),
            DualSense,
            asset!("PlayStation Series/Vector/playstation5_touchpad_press"),
        ),
    ] {
        assert_eq!(
            selection.icon(palette, output.model()).id(),
            expected_id(expected),
            "{output:?} {selection:?}"
        );
    }
}

#[test]
#[ignore = "需要GPU的无窗口事件回归"]
fn stick_rings_and_touchpad_slots_select_independently() {
    let mut palette = crate::ui::app::theme::Palette::default();
    palette.mapping_line = palette.success_text;
    use iced_controls::interaction::Event;
    use iced_controls::interaction::Shell;
    use iced_controls::interaction::clipboard;
    use iced_controls::render::renderer::Headless;

    fn contains_bounds(layout: WidgetLayout<'_>, expected: Rectangle) -> bool {
        let bounds = layout.bounds();
        (bounds.position().distance(expected.position()) < 0.01 && bounds.size() == expected.size())
            || layout
                .children()
                .any(|child| contains_bounds(child, expected))
    }

    let runtime = <iced_controls::runtime::executor::Default as iced_controls::runtime::executor::Executor>::new().unwrap();
    let mut renderer = runtime
        .block_on(<Renderer as renderer::Headless>::new(
            theme::Palette::default().font(),
            theme::TEXT_SIZE.into(),
            Some("wgpu"),
        ))
        .expect("无窗口事件回归需要可用的GPU");
    let mut sensor_tree = Tree::empty();
    let icons = Default::default();
    let changed = Default::default();
    for (device, touchpad_split) in layouts() {
        let mut diagram = Diagram::new(device);
        let profile = Layer::default();
        {
            let size = SIZES[0];
            let mut view = diagram.observe(
                palette,
                Selection::LeftStick,
                touchpad_split,
                space().width(Fill).height(Fill).into(),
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
                &Event::Window(iced_controls::runtime::window::Event::RedrawRequested(
                    iced_controls::runtime::time::Instant::now(),
                )),
                WidgetLayout::new(&node),
                mouse::Cursor::Unavailable,
                &renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut messages),
                &Rectangle::with_size(size),
            );
            let request = Request::for_view(size, Selection::LeftStick, palette, touchpad_split);
            assert!(
                matches!(messages.as_slice(), [Message::DiagramRequested(value)] if **value == request)
            );
        }
        for (prepared_size, size) in SIZES
            .into_iter()
            .map(|size| (size, size))
            .chain([(SIZES[5], SIZES[0])])
        {
            let request =
                Request::for_view(prepared_size, Selection::LeftStick, palette, touchpad_split);
            let frame = Prepared::build(device, request, diagram.frame.clone()).unwrap();
            let (presentation, _) = frame.presentation(size);
            diagram.frame = Some(frame.clone());
            let Layout { image, targets, .. } = presentation.as_ref();
            assert_eq!(
                targets
                    .iter()
                    .filter(|target| matches!(target.selection, Selection::Touchpad(_)))
                    .count(),
                device
                    .input_capabilities()
                    .touchpads()
                    .map(|id| 1 + usize::from(touchpad_split[id]))
                    .sum::<usize>(),
            );
            let offset = Vector::new(
                (size.width - presentation.size.width) / 2.0,
                (size.height - presentation.size.height) / 2.0,
            );
            let mut view = diagram.view(
                palette,
                Selection::LeftStick,
                touchpad_split,
                &profile,
                &changed,
                device.input_capabilities(),
                device.default_output,
                &icons,
            );
            let mut tree = Tree::new(&view);
            let node =
                view.as_widget_mut()
                    .layout(&mut tree, &renderer, &layout::Limits::new(size, size));
            let viewport = Rectangle::with_size(size);
            let scale = image.width / frame.builtin.geometry.bounds.width;
            if size != prepared_size {
                renderer.reset(viewport);
                view.as_widget().draw(
                    &tree,
                    &mut renderer,
                    &Theme::Dark,
                    &renderer::Style {
                        text_color: palette.secondary,
                    },
                    WidgetLayout::new(&node),
                    mouse::Cursor::Unavailable,
                    &viewport,
                );
                const DPI: f32 = 2.0;
                let width = (size.width * DPI) as u32;
                let pixels = Headless::screenshot(
                    &mut renderer,
                    Size::new(width, (size.height * DPI) as u32),
                    DPI,
                    palette.background,
                );
                let target = targets
                    .iter()
                    .find(|target| {
                        !target.selection.is_face_button()
                            && target.selection != Selection::LeftStick
                            && matches!(target.side, Side::Left)
                            && target.selection.is_supported(device.input_capabilities())
                    })
                    .unwrap();
                let index = targets
                    .iter()
                    .position(|item| item.selection == target.selection)
                    .unwrap();
                assert!(
                    contains_bounds(
                        WidgetLayout::new(&node),
                        Rectangle::new(target.button.position() + offset, Size::new(40.0, 40.0),)
                    ),
                    "拖拽期间映射按钮仍占 40×40",
                );
                assert!(
                    contains_bounds(
                        WidgetLayout::new(&node),
                        Rectangle::new(
                            target.button.center() + offset - Vector::new(16.0, 16.0),
                            Size::new(32.0, 32.0),
                        )
                    ),
                    "拖拽期间按钮图标仍占 32×32",
                );
                let [from, end] = presentation.routes[index]
                    .as_slice()
                    .last_chunk::<2>()
                    .unwrap();
                assert_button_arrival(target, &presentation.routes[index]);
                let point = *end + (*from - *end) * 0.5 + offset;
                let visible = (-2..=2).any(|dy| {
                    (-2..=2).any(|dx| {
                        let x = ((point.x * DPI) as i32 + dx) as usize;
                        let y = ((point.y * DPI) as i32 + dy) as usize;
                        let pixel = &pixels[(y * width as usize + x) * 4..][..4];
                        pixel[1] > pixel[0].saturating_add(20)
                            && pixel[1] > pixel[2].saturating_add(10)
                    })
                });
                assert!(visible, "{} 等待新布局仍应画出与按钮相连的引线", device.id);
                let mut messages = Vec::new();
                for event in [
                    mouse::Event::ButtonPressed(mouse::Button::Left),
                    mouse::Event::ButtonReleased(mouse::Button::Left),
                ] {
                    view.as_widget_mut().update(
                        &mut tree,
                        &Event::Mouse(event),
                        WidgetLayout::new(&node),
                        mouse::Cursor::Available(target.button.center() + offset),
                        &renderer,
                        &mut clipboard::Null,
                        &mut Shell::new(&mut messages),
                        &viewport,
                    );
                }
                assert!(
                    matches!(messages.as_slice(), [Message::Select(selected)] if *selected == target.selection)
                );
            }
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
                    "{} at {size:?}: 应选中触摸板槽 {:?}，实际为 {messages:?}",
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
    let request = |width, height| {
        Request::for_view(
            Size::new(width, height),
            Selection::LeftStick,
            palette,
            Touchpads::default(),
        )
    };
    let mut current = request(560.0, 360.0);
    drop(diagram.request(current));
    for (width, height) in [(576.0, 376.0), (592.0, 392.0), (608.0, 408.0)] {
        let next = request(width, height);
        drop(diagram.request(next));
        let prepared = Prepared::build(device, current, diagram.frame.clone()).unwrap();
        drop(diagram.ready(Ok(prepared.clone()), &Output::new(|_| {})));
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
    assert_eq!(diagram.ready(Ok(prepared), &Output::new(|_| {})).units(), 0);
    assert!(Arc::ptr_eq(diagram.frame.as_ref().unwrap(), &visible));
}

#[test]
fn diagram_reuses_prepared_frame_when_only_horizontal_margin_changes() {
    let device = DEVICES[0];
    let palette = Palette::default();
    let request = |width| {
        Request::for_view(
            Size::new(width, 360.0),
            Selection::LeftStick,
            palette,
            Touchpads::default(),
        )
    };
    let mut diagram = Diagram::new(device);
    let first = request(1200.0);
    drop(diagram.request(first));
    let prepared = Prepared::build(device, first, None).unwrap();
    assert!(prepared.layout.size.width < first.size.width);
    drop(diagram.ready(Ok(prepared.clone()), &Output::new(|_| {})));
    for width in (1208..1304).step_by(8) {
        assert_eq!(diagram.request(request(width as f32)).units(), 0);
        assert!(Arc::ptr_eq(diagram.frame.as_ref().unwrap(), &prepared));
    }
}

#[test]
fn returning_to_a_recent_size_reuses_routes_and_base_texture() {
    let device = DEVICES[0];
    let palette = Palette::default();
    let a = Request::for_view(
        Size::new(560.0, 360.0),
        Selection::LeftStick,
        palette,
        Touchpads::default(),
    );
    let b = Request::for_view(
        Size::new(720.0, 446.0),
        Selection::LeftStick,
        palette,
        Touchpads::default(),
    );
    let first = Prepared::build(device, a, None).unwrap();
    let second = Prepared::build(device, b, Some(first.clone())).unwrap();
    assert!(!Arc::ptr_eq(&first.layout, &second.layout));
    assert_ne!(
        first.controller.handle().id(),
        second.controller.handle().id()
    );
    let restored = Prepared::build(device, a, Some(second)).unwrap();
    assert!(Arc::ptr_eq(&restored.layout, &first.layout));
    assert_eq!(
        restored.controller.handle().id(),
        first.controller.handle().id()
    );
}

#[test]
fn diagram_keeps_only_the_latest_request_and_reuses_its_layout() {
    let device = DEVICES[0];
    let mut diagram = Diagram::new(device);
    let palette = Palette::default();
    let first = Request::for_view(
        Size::new(560.0, 360.0),
        Selection::LeftStick,
        palette,
        Touchpads::default(),
    );
    let intermediate = Request::for_view(
        Size::new(575.0, 375.0),
        Selection::LeftStick,
        palette,
        Touchpads::default(),
    );
    let latest = Request::for_view(
        first.size,
        Selection::RightStick,
        palette,
        Touchpads::default(),
    );

    let _ = diagram.request(first);
    let _ = diagram.request(intermediate);
    let _ = diagram.request(latest);
    assert_eq!(diagram.prepare.active().copied(), Some(first));
    let first_frame = Prepared::build(device, first, None).unwrap();
    let _ = diagram.ready(Ok(first_frame.clone()), &Output::new(|_| {}));
    assert_eq!(diagram.prepare.active().copied(), Some(latest));

    assert!(diagram.frame.is_none(), "过期结果不进入显示树");
    let latest_frame = Prepared::build(device, latest, Some(first_frame.clone())).unwrap();
    assert!(Arc::ptr_eq(&first_frame.layout, &latest_frame.layout));
    let _ = diagram.ready(Ok(latest_frame), &Output::new(|_| {}));
    let _ = diagram.request(latest);
    assert_eq!(diagram.prepare.active().copied(), None);
}

#[test]
#[ignore = "需要GPU的纹理首帧回归"]
fn every_selected_controller_texture_is_visible_on_its_first_frame() {
    let mut palette = crate::ui::app::theme::Palette::default();
    palette.controller_glow = palette.background;
    palette.controller_flow = palette.background;
    palette.blue = palette.warning;
    use iced_controls::render::renderer::Headless;

    let runtime = <iced_controls::runtime::executor::Default as iced_controls::runtime::executor::Executor>::new().unwrap();
    let mut renderer = runtime
        .block_on(<Renderer as Headless>::new(
            theme::Palette::default().font(),
            theme::TEXT_SIZE.into(),
            Some("wgpu"),
        ))
        .unwrap();
    for device in DEVICES {
        let builtin = Builtin::load(device, Touchpads::default()).unwrap();
        let geometry = &builtin.geometry;
        let size = Size::new(
            377.25,
            377.25 * geometry.bounds.height / geometry.bounds.width,
        );
        for dpi in [1.0, 1.25, 1.5, 2.0] {
            for shape in builtin
                .controls
                .iter()
                .filter_map(|control| control.shape.as_ref())
            {
                let image = geometry
                    .prepare(theme::controller_style(palette), size.width, Some(shape))
                    .unwrap();
                let padding = 2.0 * image.display_padding(size.width);
                let bounds =
                    Rectangle::with_size(Size::new(size.width + padding, size.height + padding));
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
                        text_color: palette.secondary,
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
                let highlighted = pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|pixel| pixel[0] > pixel[2].saturating_add(60));
                assert!(
                    visible > 500,
                    "{} DPI={dpi} 切换选区的第一帧不能丢失手柄底图，实际亮色像素{visible}",
                    device.id
                );
                assert!(highlighted, "{} DPI={dpi} 首帧必须包含局部高亮", device.id);
            }
        }
    }
}

#[test]
fn embedded_layouts_cover_device_capabilities_without_overlapping_controls() {
    for (device, split) in layouts() {
        let builtin = Builtin::load(device, split).unwrap();
        if device == &models::NINTENDO_SWITCH_PRO || device == &models::NINTENDO_SWITCH_2_PRO {
            use GamepadButton::*;

            let mut top: Vec<_> = builtin
                .controls
                .iter()
                .filter(|control| matches!(control.side, Side::Top))
                .collect();
            top.sort_by(|a, b| a.button.x.total_cmp(&b.button.x));
            let expected = [Back, Misc1, Guide, Start].map(Selection::Button);
            assert!(top.iter().map(|control| control.selection).eq(expected));
            let second_generation = device == &models::NINTENDO_SWITCH_2_PRO;
            assert!(builtin.logo.is_some(), "{} 缺少引线避让标记", device.name);
            assert_eq!(
                builtin.geometry.shape(&["misc2".into()], None).is_ok(),
                second_generation,
                "{} 底图上的 C 键与型号不符",
                device.name
            );
            for button in [Misc2, LeftPaddle1, RightPaddle1] {
                assert_eq!(
                    builtin
                        .controls
                        .iter()
                        .any(|control| control.selection == Selection::Button(button)),
                    second_generation
                );
            }
        }
        for control in &builtin.controls {
            if let Some(shape) = &control.shape {
                let (anchor, _) = source_geometry(&control.definition, Some(shape));
                assert!(
                    shape.contains(Point::from(anchor)),
                    "{} 的 {:?} 连接点不在对应 SVG 轮廓内",
                    device.id,
                    control.selection
                );
            }
        }
        let regions: Vec<_> = builtin
            .controls
            .iter()
            .filter_map(|control| match control.selection {
                Selection::Touchpad(region) => Some((region, control.shape.as_ref().unwrap())),
                _ => None,
            })
            .collect();
        for (region, shape) in &regions {
            let center = shape.bounds().center();
            assert!(shape.contains(center), "{region:?}");
            assert!(
                !regions
                    .iter()
                    .any(|(other, shape)| other != region && shape.contains(center))
            );
        }
        for size in SIZES
            .into_iter()
            .chain([Size::new(468.0, 576.0), Size::new(1058.0, 651.0)])
        {
            let layout = builtin.routed_layout(size);
            let Layout { image, targets, .. } = layout.as_ref();
            assert!(image.y > 0.0 && (image.center_y() - size.height / 2.0).abs() < 0.001);
            assert_eq!(
                targets.len(),
                Selection::available(device.input_capabilities(), split).count()
            );
            for (index, target) in targets.iter().enumerate() {
                let button = target.button;
                assert!(button.x >= 0.0 && button.x + button.width <= size.width);
                assert!(button.y >= 0.0 && button.y + button.height <= size.height);
                if size.width >= CANVAS.width && size.height >= CANVAS.height {
                    let fit = (size.width / CANVAS.width).min(size.height / CANVAS.height);
                    let (inset, extra) = match target.side {
                        Side::Top => (button.y, size.height - CANVAS.height * fit),
                        Side::Bottom => (
                            size.height - button.y - button.height,
                            size.height - CANVAS.height * fit,
                        ),
                        Side::Left => (button.x, size.width - CANVAS.width * fit),
                        Side::Right => (
                            size.width - button.x - button.width,
                            size.width - CANVAS.width * fit,
                        ),
                    };
                    assert!(
                        (inset - extra / 2.0 - 12.0).abs() < 0.001,
                        "{} {size:?}: {button:?}",
                        device.id
                    );
                }
                for other in &targets[index + 1..] {
                    assert!(
                        target
                            .button
                            .intersection(&other.button)
                            .is_none_or(|overlap| overlap.width.min(overlap.height) < 0.001),
                        "{} {size:?}: {:?} {:?}",
                        device.id,
                        target.button,
                        other.button
                    );
                }
            }
        }
    }
}

#[test]
fn external_controls_route_around_face_buttons_without_changing_x_departure() {
    for (device, split) in layouts() {
        let builtin = Builtin::load(device, split).unwrap();
        for size in SIZES {
            let layout = builtin.routed_layout(size);
            let mut faces = layout
                .targets
                .iter()
                .filter(|target| target.selection.is_face_button())
                .map(|target| target.source)
                .collect::<Vec<_>>();
            faces.push(face_center_hull(&layout.targets).unwrap());
            for (target, route) in layout.targets.iter().zip(&layout.routes) {
                assert!(
                    route.len() >= 2,
                    "{} at {size:?}",
                    target.selection.label(device, device.input_capabilities())
                );
                if let Some(bounds) = layout.logo {
                    let logo = Obstacle::Rectangle(bounds);
                    assert!(
                        route.windows(2).all(|pair| !logo.hits(pair[0], pair[1])),
                        "{} {size:?}: 引线穿过型号标记 {route:?}",
                        device.name
                    );
                }
                if !target.selection.is_face_button() {
                    assert!(
                        route
                            .windows(2)
                            .all(|pair| faces.iter().all(|face| !face.hits(pair[0], pair[1]))),
                        "{} at {size:?}: 外部引线穿过四主键区域 {route:?}",
                        target.selection.label(device, device.input_capabilities())
                    );
                }
                if device.touchpads.is_empty()
                    && target.selection == Selection::Button(GamepadButton::West)
                {
                    assert_eq!(route[0].x, route[1].x, "{size:?}: 左侧面键应先竖直出线");
                }
            }
        }
    }
}

#[test]
fn playstation_back_and_start_routes_clear_the_touchpad() {
    for (device, split) in DEVICES
        .iter()
        .filter(|device| device.touchpads.len() == 1)
        .flat_map(|device| [(device, false), (device, true)])
    {
        let builtin = Builtin::load(
            device,
            Touchpads {
                first: split,
                ..Default::default()
            },
        )
        .unwrap();
        for size in SIZES
            .into_iter()
            .chain([Size::new(864.0, 535.2), Size::new(922.0, 570.0)])
        {
            let layout = builtin.routed_layout(size);
            for (target, route) in layout.targets.iter().zip(&layout.routes) {
                if matches!(
                    target.selection,
                    Selection::Button(GamepadButton::Back | GamepadButton::Start)
                ) {
                    assert_button_arrival(target, route);
                    if !split {
                        let touchpad = layout
                            .targets
                            .iter()
                            .find(|other| matches!(other.selection, Selection::Touchpad(_)))
                            .unwrap();
                        // 引线可以沿避障框边缘走，容许投影后的浮点舍入。
                        let obstacle = Obstacle::Rectangle(touchpad.source.bounds().expand(-0.01));
                        assert!(
                            route
                                .array_windows()
                                .all(|[from, to]| { from.y >= to.y && !obstacle.hits(*from, *to) }),
                            "{} {size:?} {:?} 的引线应向上绕开整板：{route:?}",
                            device.id,
                            target.selection
                        );
                    }
                    let [source, departure, bend, end] = route.as_slice() else {
                        panic!(
                            "{} {size:?} {:?} 的引线应为竖线、斜线、竖线：{route:?}",
                            device.id, target.selection
                        );
                    };
                    assert_eq!(source.x, departure.x);
                    assert_eq!(bend.x, end.x);
                    assert!(
                        source.y > departure.y && departure.y > bend.y && bend.y > end.y,
                        "{} {size:?} {:?} 的引线应持续向上：{route:?}",
                        device.id,
                        target.selection
                    );
                }
            }
        }
    }
}

#[test]
fn triangle_leader_clears_circle() {
    for device in DEVICES.iter().filter(|device| device.touchpads.len() == 1) {
        let builtin = Builtin::load(device, Touchpads::default()).unwrap();
        for size in SIZES {
            let layout = builtin.routed_layout(size);
            let triangle = layout
                .targets
                .iter()
                .position(|target| target.selection == Selection::Button(GamepadButton::North))
                .unwrap();
            let circle = layout
                .targets
                .iter()
                .find(|target| target.selection == Selection::Button(GamepadButton::East))
                .unwrap();
            let route = &layout.routes[triangle];
            assert!(
                route.len() >= 2
                    && route
                        .array_windows::<2>()
                        .all(|[from, to]| !circle.source.hits(*from, *to)),
                "{} {size:?} 三角引线缺失或穿过圆圈键: {route:?}",
                device.id
            );
        }
    }
}

#[test]
fn small_canvases_never_submit_empty_mesh_buffers() {
    let palette = crate::ui::app::theme::Palette::default();
    for device in DEVICES {
        let builtin = Builtin::load(device, Touchpads::default()).unwrap();
        let mut empty = false;
        for size in [
            Size::new(200.0, 200.0),
            Size::new(120.0, 30.0),
            Size::new(1.0, 1.0),
            Size::new(200.0, 0.0),
            Size::new(0.0, 200.0),
            Size::ZERO,
        ] {
            let layout = builtin.routed_layout(size);
            let cache = link_meshes(
                &layout,
                builtin.controls[0].selection,
                [palette.blue, palette.mapping_line],
                layout.image.width.max(1.0),
            )
            .overlay
            .mesh;
            empty |= cache.is_empty();
            for mesh in cache.batch() {
                assert!(!mesh.indices().is_empty(), "{} at {size:?}", device.id);
                let mesh::Mesh::Solid { buffers, .. } = mesh else {
                    panic!("引线只使用纯色网格");
                };
                assert!(!buffers.vertices.is_empty());
                assert!(
                    buffers
                        .vertices
                        .iter()
                        .all(|vertex| vertex.position.iter().all(|value| value.is_finite())),
                    "{} {size:?}",
                    device.id
                );
            }
        }
        assert!(empty, "{} 的零空间应省略引线网格", device.id);
    }
}

#[test]
fn presentation_follows_individual_resize_pixels() {
    let palette = Palette::default();
    let size = Size::new(640.0, 400.0);
    let request = Request::for_view(size, Selection::LeftStick, palette, Touchpads::default());
    let previous = Prepared::build(DEVICES[0], request, None).unwrap();
    let next_size = Size::new(size.width + 1.0, size.height + 1.0);
    let (preview, _) = previous.presentation(next_size);
    let next_request =
        Request::for_view(next_size, request.selection, palette, Touchpads::default());
    let next = Prepared::build(DEVICES[0], next_request, Some(previous.clone())).unwrap();
    assert!(preview.image.width > previous.layout.image.width);
    assert_eq!(preview.image, next.layout.image);
    assert_ne!(preview.targets[0].button, previous.layout.targets[0].button);
    assert_eq!(preview.targets[0].button, next.layout.targets[0].button);
    assert_eq!(preview.targets[0].button.size(), Size::new(40.0, 40.0));
    assert_eq!(
        previous.controller.handle().id(),
        next.controller.handle().id()
    );
}

#[test]
fn resizing_keeps_the_same_routes_during_drag_and_when_textures_arrive() {
    let palette = Palette::default();
    let large = Request::for_view(
        SIZES[5],
        Selection::LeftStick,
        palette,
        Touchpads::default(),
    );
    for device in DEVICES {
        let previous = Prepared::build(device, large, None).unwrap();
        let mut last = previous.presentation(Size::new(704.0, 450.0)).0;
        for width in 705..=720 {
            let (current, _) = previous.presentation(Size::new(width as f32, 450.0));
            for (before, after) in last.routes.iter().zip(&current.routes) {
                assert_eq!(before.len(), after.len(), "{} {width}px", device.id);
                for (from, to) in before.iter().zip(after) {
                    assert!(
                        from.distance(*to) <= 2.0,
                        "{} {width}px：折点从 {from:?} 跳到 {to:?}",
                        device.id
                    );
                }
            }
            last = current;
        }
        for size in [
            SIZES[4],
            SIZES[3],
            SIZES[1],
            SIZES[0],
            Size::new(620.0, SIZES[5].height),
            Size::new(SIZES[5].width, 390.0),
        ] {
            let (preview, _) = previous.presentation(size);
            assert_ne!(preview.size, previous.layout.size);
            let request = Request::for_view(size, large.selection, palette, Touchpads::default());
            let settled = Prepared::build(device, request, Some(previous.clone())).unwrap();
            for (target, (before, after)) in preview
                .targets
                .iter()
                .zip(preview.routes.iter().zip(&settled.layout.routes))
            {
                assert_eq!(
                    before, after,
                    "{} {size:?} {:?} 在后台结果到达后改变了走线",
                    device.id, target.selection
                );
            }
            for (target, route) in preview.targets.iter().zip(&preview.routes) {
                assert_button_arrival(target, route);
                for [before, corner, after] in route.array_windows::<3>() {
                    let incoming = *corner - *before;
                    let outgoing = *after - *corner;
                    assert!(
                        incoming.x * outgoing.x + incoming.y * outgoing.y > 0.0,
                        "{} {size:?} {:?} 的预览引线出现直角：{route:?}",
                        device.id,
                        target.selection
                    );
                }
                for [start, end] in route.array_windows::<2>() {
                    let delta = *end - *start;
                    assert!(
                        delta.x.abs() < 0.001
                            || delta.y.abs() < 0.001
                            || (delta.x.abs() - delta.y.abs()).abs() < 0.001,
                        "{} {size:?} {:?} 出现非 45° 的斜线：{route:?}",
                        device.id,
                        target.selection
                    );
                    assert!(
                        preview.targets.iter().all(|other| {
                            other.selection == target.selection
                                || !Obstacle::Rectangle(other.button).hits(*start, *end)
                        }),
                        "{} {size:?} {:?} 的预览引线穿过其他按钮",
                        device.id,
                        target.selection
                    );
                }
            }
        }
    }
}

#[test]
fn stick_and_press_leaders_overlap_as_they_leave_the_outline() {
    for (device, split) in layouts().filter(|(device, _)| !device.touchpads.is_empty()) {
        let builtin = Builtin::load(device, split).unwrap();
        for size in SIZES {
            let layout = builtin.routed_layout(size);
            let route = |selection| {
                let index = layout
                    .targets
                    .iter()
                    .position(|target| target.selection == selection)
                    .unwrap();
                &layout.routes[index]
            };
            for (axis, button) in [
                (Selection::LeftStick, GamepadButton::LeftStick),
                (Selection::RightStick, GamepadButton::RightStick),
            ] {
                let stick = route(axis);
                let press = route(Selection::Button(button));
                if device == &models::STEAM_CONTROLLER {
                    for points in [stick, press] {
                        let [from, bend, join, end] = points.as_slice() else {
                            panic!("{size:?} {axis:?} 应仅有两个转折：{points:?}");
                        };
                        assert_eq!(from.y, bend.y);
                        assert_eq!(join.y, end.y);
                        assert!(((join.x - bend.x).abs() - (join.y - bend.y).abs()).abs() < 0.001);
                    }
                    assert_eq!(stick[1], press[1]);
                }
                let [start, next] = *stick.first_chunk::<2>().unwrap();
                let direction = (next - start) / start.distance(next);
                let [press_start, press_next] = *press.first_chunk::<2>().unwrap();
                let along = |point: Point| {
                    let delta = point - start;
                    assert!(
                        (delta.x * direction.y - delta.y * direction.x).abs() < 0.001,
                        "{} {size:?} {axis:?}: {stick:?}, {press:?}",
                        device.id
                    );
                    delta.x * direction.x + delta.y * direction.y
                };
                // 内外圈分别裁剪，首段仍沿同一条射线出发，有可见的重叠。
                let from = along(press_start);
                let to = along(press_next);
                assert!(to.min(start.distance(next)) - from.max(0.0) > 5.0);
                assert_ne!(stick.last(), press.last());
                for (selected, route) in [(axis, stick), (Selection::Button(button), press)] {
                    let mesh = link_meshes(
                        &layout,
                        selected,
                        [Color::WHITE, Color::BLACK],
                        layout.image.width,
                    );
                    assert_eq!(
                        mesh.underlay.is_some(),
                        selected == Selection::Button(button)
                    );
                    let [mesh::Mesh::Solid { buffers, .. }] = mesh.overlay.mesh.batch() else {
                        panic!("前景引线应共用一份网格");
                    };
                    let highlight = (route.len() - 1) * 6;
                    let start = buffers.indices.len() - highlight;
                    assert!(
                        buffers.indices[start..].iter().all(|&index| {
                            buffers.vertices[index as usize].color == color::pack(Color::WHITE)
                        }),
                        "{} {size:?} {selected:?} 高亮引线应最后绘制",
                        device.id
                    );
                }
            }
        }
    }
}

#[test]
#[ignore = "需要 GPU 的跨型号手柄图连续帧回归"]
fn device_switch_keeps_the_last_rendered_diagram_until_the_new_one_is_ready() {
    use iced_controls::interaction::Event;
    use iced_controls::interaction::Shell;
    use iced_controls::interaction::clipboard;
    use iced_controls::render::renderer::Headless;

    use crate::ui::pages::catalog;
    use crate::ui::pages::catalog::Catalog;
    use crate::ui::pages::mapping::workspace::Message::ButtonMapping;
    use crate::ui::pages::mapping::workspace::Message::Catalog as CatalogEvent;
    use crate::ui::pages::mapping::workspace::Workspace;
    use crate::ui::test_helpers::default_snapshot;

    let temp = std::env::temp_dir().canonicalize().unwrap();
    let directory = temp.join(format!("padnorm-device-diagram-{}", std::process::id()));
    std::fs::create_dir(&directory).unwrap();
    let mut catalog = Catalog::new_test(directory.clone());
    let mut workspace = Workspace::new(Output::new(|_| {}));
    let runtime = <iced_controls::runtime::executor::Default as iced_controls::runtime::executor::Executor>::new().unwrap();
    let palette = Palette::default();
    let mut renderer = runtime
        .block_on(<Renderer as Headless>::new(
            palette.font(),
            theme::TEXT_SIZE.into(),
            Some("wgpu"),
        ))
        .unwrap();
    let icons = Default::default();
    let registry = Default::default();
    let mut tree = Tree::empty();
    let size = Size::new(760.0, 700.0);
    let viewport = Rectangle::with_size(size);
    let now = std::time::Instant::now() + std::time::Duration::from_secs(4);
    let mut draw = |workspace: &Workspace, catalog: &Catalog| {
        let page = workspace.view(palette, catalog, &registry, &icons);
        let mut view = (page.body)(palette);
        tree.diff(&view);
        let node =
            view.as_widget_mut()
                .layout(&mut tree, &renderer, &layout::Limits::new(size, size));
        let mut messages = Vec::new();
        view.as_widget_mut().update(
            &mut tree,
            &Event::Window(iced_controls::runtime::window::Event::RedrawRequested(now)),
            WidgetLayout::new(&node),
            mouse::Cursor::Unavailable,
            &renderer,
            &mut clipboard::Null,
            &mut Shell::new(&mut messages),
            &viewport,
        );
        renderer.reset(viewport);
        view.as_widget().draw(
            &tree,
            &mut renderer,
            &Theme::Dark,
            &renderer::Style::default(),
            WidgetLayout::new(&node),
            mouse::Cursor::Unavailable,
            &viewport,
        );
        let pixels =
            Headless::screenshot(&mut renderer, Size::new(760, 700), 1.0, palette.background);
        // 略去顶部层选择器，只比较手柄图、引线和所有映射图标。
        (pixels[760 * 240 * 4..].to_vec(), messages)
    };
    let mut ready = Vec::new();
    let mut delayed = None;
    for device in [
        &models::DUALSENSE_EDGE,
        &models::XBOX_360,
        &models::STEAM_CONTROLLER,
    ] {
        workspace.select(Some(device), None, &catalog);
        drop(catalog.select(Some(device)));
        if !ready.is_empty() {
            assert!(draw(&workspace, &catalog).0 == ready, "等待配置时旧图消失");
        }
        drop(workspace.update(
            CatalogEvent(catalog::Message::Synced(
                device.id,
                0,
                std::time::Instant::now(),
                Arc::new(default_snapshot(&directory, device)),
            )),
            &mut catalog,
            &registry,
        ));
        let (waiting, messages) = draw(&workspace, &catalog);
        if !ready.is_empty() {
            assert!(waiting == ready, "等待新图时旧图发生变化");
        }
        let [ButtonMapping(id, Message::DiagramRequested(request))] = messages.as_slice() else {
            panic!("未请求新设备的手柄图：{messages:?}");
        };
        assert_eq!(*id, device.id);
        drop(workspace.update(messages[0].clone(), &mut catalog, &registry));
        let frame = Prepared::build(device, **request, None).unwrap();
        let result = ButtonMapping(id, Message::DiagramReady(Ok(frame)));
        // 第二台设备的回执晚于第三台的请求，不能覆盖当前可见图。
        if device.id == models::XBOX_360.id {
            delayed = Some(result);
            continue;
        }
        if let Some(late) = delayed.take() {
            drop(workspace.update(late, &mut catalog, &registry));
            assert!(draw(&workspace, &catalog).0 == waiting);
            assert!(!workspace.pages[models::XBOX_360.id].diagram.has_frame());
        }
        drop(workspace.update(result, &mut catalog, &registry));
        let (updated, _) = draw(&workspace, &catalog);
        assert!(updated != waiting, "准备完成后未换图");
        if ready.is_empty() {
            ready = updated;
        }
    }
    workspace.select(Some(&models::DUALSENSE_EDGE), None, &catalog);
    assert!(
        draw(&workspace, &catalog).0 == ready,
        "返回有缓存的设备应直接出图"
    );
    // 访问第三个型号时只淘汰最早的手柄图，草稿页仍在。
    let old = Arc::downgrade(
        workspace.pages[models::STEAM_CONTROLLER.id]
            .diagram
            .frame
            .as_ref()
            .unwrap(),
    );
    workspace.select(Some(&models::XBOX_360), None, &catalog);
    assert!(old.upgrade().is_none());
    assert_eq!(workspace.pages.len(), 3);
    assert!(draw(&workspace, &catalog).0 == ready);
    workspace.select(None, None, &catalog);
    assert!(
        workspace
            .pages
            .values()
            .all(|page| !page.diagram.has_frame())
    );
    assert!(
        draw(&workspace, &catalog).0 != ready,
        "无设备时应恢复连接提示"
    );
    assert_eq!(
        directory.canonicalize().unwrap().parent(),
        Some(temp.as_path())
    );
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
#[ignore = "需要 GPU 的选区和触摸板分区切换连续帧回归"]
fn selection_and_touchpad_split_keep_flow_and_top_glow() {
    use iced_controls::interaction::Event;
    use iced_controls::interaction::Shell;
    use iced_controls::interaction::clipboard;
    use iced_controls::render::renderer::Headless;

    let runtime = <iced_controls::runtime::executor::Default as iced_controls::runtime::executor::Executor>::new().unwrap();
    let mut renderer = runtime
        .block_on(<Renderer as Headless>::new(
            theme::Palette::default().font(),
            theme::TEXT_SIZE.into(),
            Some("wgpu"),
        ))
        .unwrap();
    let mut palette = Palette::default();
    palette.background = Color::BLACK;
    #[expect(
        clippy::disallowed_methods,
        reason = "绘制夹具用独立的蓝绿通道区分顶部外发光和流光"
    )]
    {
        palette.controller_glow = Color::from_rgb8(0, 0, 255);
        palette.controller_flow = Color::from_rgb8(0, 255, 0);
    }
    let device = DEVICES[0];
    let mut diagram = Diagram::new(device);
    let draft = Layer::default();
    let changed = Default::default();
    let icons = Default::default();
    let mut tree = Tree::empty();
    let size = SIZES[3];
    let physical = Size::new(size.width as u32, size.height as u32);
    let viewport = Rectangle::with_size(size);
    let stride = physical.width as usize * 4;
    let mut previous: Option<(f32, Vec<u8>)> = None;
    for (selected, split, ready) in [
        (Selection::RightStick, false, true),
        (Selection::Button(GamepadButton::RightStick), false, true),
        (Selection::RightStick, false, true),
        (Selection::RightStick, true, false),
        (Selection::RightStick, true, true),
        (Selection::RightStick, false, false),
        (Selection::RightStick, false, true),
    ] {
        if ready {
            let request = Request::for_view(
                size,
                selected,
                palette,
                Touchpads {
                    first: split,
                    ..Default::default()
                },
            );
            let frame = Prepared::build(device, request, diagram.frame.clone()).unwrap();
            diagram.frame = Some(frame);
        }
        let mut view = diagram.view(
            palette,
            selected,
            Touchpads {
                first: split,
                ..Default::default()
            },
            &draft,
            &changed,
            device.input_capabilities(),
            device.default_output,
            &icons,
        );
        tree.diff(&view);
        let node =
            view.as_widget_mut()
                .layout(&mut tree, &renderer, &layout::Limits::new(size, size));
        if previous.is_none() {
            // 先让流光远离初始相位，之后在同一时刻对比切换前后的绘制。
            let now =
                iced_controls::runtime::time::Instant::now() + std::time::Duration::from_secs(4);
            view.as_widget_mut().update(
                &mut tree,
                &Event::Window(iced_controls::runtime::window::Event::RedrawRequested(now)),
                WidgetLayout::new(&node),
                mouse::Cursor::Unavailable,
                &renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut Vec::new()),
                &viewport,
            );
        }
        let elapsed = SvgImage::flow_elapsed(&tree).expect("后台准备新帧时仍显示手柄图");
        assert!(elapsed > 1.0, "{selected:?} 的流光进度被重置：{elapsed}");
        renderer.reset(viewport);
        view.as_widget().draw(
            &tree,
            &mut renderer,
            &Theme::Dark,
            &renderer::Style {
                text_color: palette.secondary,
            },
            WidgetLayout::new(&node),
            mouse::Cursor::Unavailable,
            &viewport,
        );
        let pixels = Headless::screenshot(&mut renderer, physical, 1.0, palette.background);
        // 只采样左扳机正上方，避开整板和分区模式下位置不同的顶部按钮。
        let layout = &diagram.frame.as_ref().unwrap().layout;
        let trigger = layout
            .targets
            .iter()
            .find(|target| target.selection == Selection::Button(GamepadButton::LeftTrigger))
            .unwrap();
        let top_glow: Vec<_> = pixels
            .chunks_exact(stride)
            .take(layout.image.y as usize - 2)
            .map(|row| row[trigger.anchor.x as usize * 4 + 2])
            .collect();
        assert!(
            top_glow[0] == 0 && top_glow.iter().any(|&blue| blue > 5),
            "{selected:?} 的顶部外发光应在画布内渐隐"
        );
        assert!(
            pixels[pixels.len() - stride..]
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| pixel[2] == 0),
            "{selected:?} 的底部外发光应在画布内渐隐"
        );
        if let Some((phase, glow)) = &previous {
            assert_eq!(elapsed, *phase, "{selected:?} 的流光相位发生跳变");
            assert!(
                top_glow
                    .iter()
                    .zip(glow)
                    .all(|(before, after)| before.abs_diff(*after) <= 1),
                "{selected:?} 的顶部光晕发生跳变"
            );
        } else {
            previous = Some((elapsed, top_glow));
        }
    }
}

#[test]
#[ignore = "需要 GPU 的引线与高亮轮廓接缝回归"]
fn highlighted_leaders_touch_their_own_outlines() {
    for button in [
        GamepadButton::RightStick,
        GamepadButton::East,
        GamepadButton::North,
    ] {
        assert_highlighted_leader_connection("wgpu", Selection::Button(button));
    }
}

#[test]
fn software_renderer_keeps_the_highlighted_leader_connected() {
    assert_highlighted_leader_connection("tiny-skia", Selection::Button(GamepadButton::RightStick));
}

fn assert_highlighted_leader_connection(backend: &str, selected: Selection) {
    use iced_controls::render::renderer::Headless;
    let mut palette = Palette::default();
    #[expect(
        clippy::disallowed_methods,
        reason = "接缝采样用独立的红绿通道区分高亮引线和普通引线"
    )]
    {
        palette.blue = Color::from_rgb8(240, 10, 20);
        palette.mapping_line = Color::from_rgb8(0, 255, 0);
    }
    let runtime = <iced_controls::runtime::executor::Default as iced_controls::runtime::executor::Executor>::new().unwrap();
    let mut renderer = runtime
        .block_on(<Renderer as Headless>::new(
            theme::Palette::default().font(),
            theme::TEXT_SIZE.into(),
            Some(backend),
        ))
        .unwrap();
    let device = DEVICES[0];
    let mut diagram = Diagram::new(device);
    let layer = Layer::default();
    let changed = Default::default();
    let icons = Default::default();
    for (prepared_size, size) in SIZES
        .into_iter()
        .map(|size| (size, size))
        .chain([(SIZES[5], SIZES[0])])
    {
        let frame = Prepared::build(
            device,
            Request::for_view(prepared_size, selected, palette, Touchpads::default()),
            diagram.frame.clone(),
        )
        .unwrap();
        let (layout, links) = frame.presentation(size);
        diagram.frame = Some(frame);
        // 圆键裁剪后首段可能短于采样范围，越过折点时沿下一段继续采样。
        let offset = Vector::new(
            (size.width - layout.size.width) / 2.0,
            (size.height - layout.size.height) / 2.0,
        );
        let vertices: Vec<_> = highlighted_mesh_points(&links.overlay.mesh, palette.blue).collect();
        let along = |mut distance: f32| {
            for &[[a, b], [c, d]] in vertices.as_chunks::<2>().0.array_windows::<2>() {
                let start = a + (b - a) * 0.5;
                let end = c + (d - c) * 0.5;
                let length = start.distance(end);
                if distance <= length {
                    let direction = (end - start) / length;
                    let normal = Vector::new(-direction.y, direction.x);
                    return (start + offset + direction * distance, normal);
                }
                distance -= length;
            }
            panic!("{selected:?} 引线长度不足以覆盖接缝采样范围");
        };
        let mut view = diagram.view(
            palette,
            selected,
            Touchpads::default(),
            &layer,
            &changed,
            device.input_capabilities(),
            device.default_output,
            &icons,
        );
        let mut tree = Tree::new(&view);
        let node =
            view.as_widget_mut()
                .layout(&mut tree, &renderer, &layout::Limits::new(size, size));
        let viewport = Rectangle::with_size(size);
        for dpi in [1.0, 1.25, 1.5, 2.0] {
            renderer.reset(viewport);
            view.as_widget().draw(
                &tree,
                &mut renderer,
                &Theme::Dark,
                &renderer::Style {
                    text_color: palette.secondary,
                },
                WidgetLayout::new(&node),
                mouse::Cursor::Unavailable,
                &viewport,
            );
            let physical = Size::new(
                (size.width * dpi).ceil() as u32,
                (size.height * dpi).ceil() as u32,
            );
            let pixels = Headless::screenshot(&mut renderer, physical, dpi, palette.background);
            if selected == Selection::Button(GamepadButton::RightStick)
                && size == SIZES[3]
                && dpi == 2.0
            {
                // 这里位于选中外圈描边的内半部，旧顺序会被绿色的普通轴引线覆盖。
                let (seam, _) = along(-0.4);
                // 缩放后接缝通常落在像素之间，按相邻像素中心插值，避免取到描边内沿。
                let x = seam.x * dpi - 0.5;
                let y = seam.y * dpi - 0.5;
                let [top, bottom] = [y as usize, y as usize + 1].map(|row| {
                    let [left, right] = [x as usize, x as usize + 1].map(|col| {
                        let i = (row * physical.width as usize + col) * 4;
                        f32::from(pixels[i]) - f32::from(pixels[i + 1])
                    });
                    left + (right - left) * x.fract()
                });
                let contrast = top + (bottom - top) * y.fract();
                assert!(
                    contrast > 40.0,
                    "R3 接缝处被普通轴引线覆盖，红绿差值 {contrast}"
                );
            }
            let samples: Vec<_> = (-5..=8)
                .map(|step| {
                    let (center, normal) = along(step as f32 / dpi);
                    (-1..=1).any(|across| {
                        let point = center + normal * (across as f32 / dpi);
                        let x = (point.x * dpi).floor() as usize;
                        let y = (point.y * dpi).floor() as usize;
                        let pixel = &pixels[(y * physical.width as usize + x) * 4..][..4];
                        pixel[0] > pixel[2].saturating_add(20)
                    })
                })
                .collect();
            let first = samples.iter().position(|hit| *hit).unwrap();
            assert!(
                first <= 5 && samples[first..].iter().all(|hit| *hit),
                "{selected:?} {prepared_size:?} → {size:?} DPI {dpi}: {samples:?}"
            );
        }
    }
}

#[test]
fn highlighted_face_button_caps_stay_in_the_outer_half_of_the_outline() {
    for device in DEVICES {
        let builtin = Builtin::load(device, Touchpads::default()).unwrap();
        let raster_width = builtin.routed_layout(CANVAS).image.width;
        for size in SIZES {
            let layout = builtin.routed_layout(size);
            // 拖动时使用原有的纹理宽度，线帽需贴合实际投影后的描边。
            let outline = SvgImage::outline_half_width(layout.image.width, raster_width);
            for target in &layout.targets {
                let Some(radius) = target.face_radius else {
                    continue;
                };
                let links = link_meshes(
                    &layout,
                    target.selection,
                    [Color::WHITE, Color::BLACK],
                    raster_width,
                );
                let mut cap = highlighted_mesh_points(&links.overlay.mesh, Color::WHITE);
                let first = cap.next().unwrap();
                let second = cap.next().unwrap();
                assert!(
                    [first, second].into_iter().all(|point| {
                        (point.distance(target.anchor) - radius - outline * 0.5).abs() < 0.005
                    }),
                    "{} {size:?} {:?}: {first:?} → {second:?}",
                    device.id,
                    target.selection
                );
            }
        }
    }
}

fn highlighted_mesh_points(links: &mesh::Cache, accent: Color) -> impl Iterator<Item = Point> + '_ {
    let [mesh::Mesh::Solid { buffers, .. }] = links.batch() else {
        panic!("缺少引线网格");
    };
    let accent = color::pack(accent);
    buffers
        .vertices
        .iter()
        .filter(move |vertex| vertex.color == accent)
        .map(|vertex| Point::from(vertex.position))
}

#[test]
fn all_controls_keep_a_route_when_resized() {
    let mut missing = Vec::new();
    for (device, split) in layouts() {
        let builtin = Builtin::load(device, split).unwrap();
        for size in SIZES {
            let size = Request::for_view(size, Selection::LeftStick, Palette::default(), split)
                .layout_size();
            let layout = builtin.routed_layout(size);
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
                    target.selection.label(device, device.input_capabilities())
                );
                if route.len() >= 2 {
                    assert_button_arrival(target, route);
                }
                for edge in route.windows(2) {
                    let delta = edge[1] - edge[0];
                    assert!(
                        delta.x.abs() < 0.001
                            || delta.y.abs() < 0.001
                            || (delta.x.abs() - delta.y.abs()).abs() < 0.001,
                        "{} at {size:?}: {route:?}",
                        target.selection.label(device, device.input_capabilities())
                    );
                }
            }
        }
    }
    assert!(missing.is_empty(), "没有可行引线：{missing:?}");
}

const RASTER_PADDING: f32 = 42.0;
const RASTER_SCALE: f32 = 2.0;

fn sample(
    prepared: &SvgImage,
    geometry: &SvgGeometry,
    point: Point,
    size: f32,
) -> ([u8; 4], [u8; 4]) {
    let scale = size / geometry.bounds.width;
    let x = ((RASTER_PADDING + (point.x - geometry.bounds.x) * scale) * RASTER_SCALE) as u32;
    let y = ((RASTER_PADDING + (point.y - geometry.bounds.y) * scale) * RASTER_SCALE) as u32;
    let iced_controls::render::image::Handle::Rgba { width, pixels, .. } = prepared.handle() else {
        panic!("预期 RGBA 底图");
    };
    let original = pixels.as_chunks::<4>().0[(y * width + x) as usize];
    let Some((
        [left, top],
        iced_controls::render::image::Handle::Rgba {
            width,
            height,
            pixels,
            ..
        },
    )) = prepared.highlight()
    else {
        return (original, original);
    };
    if x >= left && x < left + width && y >= top && y < top + height {
        let selected = pixels.as_chunks::<4>().0[((y - top) * width + x - left) as usize];
        (original, selected)
    } else {
        (original, original)
    }
}

#[test]
#[ignore = "需要GPU的 Xbox 扳机与肩键间隙回归"]
fn xbox_trigger_gaps_keep_the_outer_glow() {
    use iced_controls::render::renderer::Headless;

    let geometry = SvgGeometry::from_line_art(controller_art(&models::XBOX_360).0).unwrap();
    #[expect(clippy::disallowed_methods, reason = "测试以红色通道单独测量外发光")]
    let style = iced_controls::graphics::SvgStyle {
        foreground: Color::BLACK,
        outer_glow: Color::from_rgb8(255, 0, 0),
        ..Default::default()
    };
    let content_width = 320.0;
    let scale = content_width / geometry.bounds.width;
    let content = Size::new(content_width, geometry.bounds.height * scale);
    let prepared = geometry.prepare(style, content.width, None).unwrap();
    let padding = prepared.display_padding(content.width);
    let size = Size::new(
        content.width + 2.0 * padding,
        content.height + 2.0 * padding,
    );
    let width = (size.width * RASTER_SCALE).ceil() as u32;
    let height = (size.height * RASTER_SCALE).ceil() as u32;
    let bounds = Rectangle::with_size(size);
    let runtime = <iced_controls::runtime::executor::Default as iced_controls::runtime::executor::Executor>::new().unwrap();
    let mut renderer = runtime
        .block_on(<Renderer as Headless>::new(
            theme::Palette::default().font(),
            theme::TEXT_SIZE.into(),
            Some("wgpu"),
        ))
        .unwrap();
    let mut view: Element<'_, ()> = prepared.view(content);
    let mut tree = Tree::new(&view);
    let node = view
        .as_widget_mut()
        .layout(&mut tree, &renderer, &layout::Limits::new(size, size));
    renderer.reset(bounds);
    view.as_widget().draw(
        &tree,
        &mut renderer,
        &Theme::Dark,
        &renderer::Style {
            text_color: Color::WHITE,
        },
        WidgetLayout::new(&node),
        mouse::Cursor::Unavailable,
        &bounds,
    );
    let pixels = Headless::screenshot(
        &mut renderer,
        Size::new(width, height),
        RASTER_SCALE,
        Color::BLACK,
    );
    for (x, y) in [(756.0, 133.3), (770.4, 135.5), (785.0, 138.9)] {
        for x in [x, 1200.0 - x] {
            let px = ((padding + (x - geometry.bounds.x) * scale) * RASTER_SCALE) as u32;
            let py = ((padding + (y - geometry.bounds.y) * scale) * RASTER_SCALE) as u32;
            let red = pixels[((py * width + px) * 4) as usize];
            assert!(red > 20, "Xbox 扳机与肩键间隙 ({x}, {y}) 失去外发光：{red}");
        }
    }
}

#[test]
fn button_symbols_keep_their_stroke_width_at_different_sizes() {
    let palette = theme::controller_style(Palette::default());
    let playstation = |center_x: f32| {
        [
            (center_x, 246.774, false),
            (center_x - 51.0, 279.684, false),
            (center_x + 51.0 + 13.473, 290.538, true),
        ]
    };
    // 垂直于笔画采样，避开交点和斜线。
    let xbox = [
        (784.619, 231.693, true),
        (784.619, 324.693, false),
        (825.119, 278.693, true),
    ];
    let nintendo_switch_pro = [
        (716.0, 293.177, true),  // Y 的竖线
        (822.0, 290.177, false), // A 的横线
        (761.5, 337.177, true),  // B 的竖线
        (595.75, 429.677, true), // C 的左缘
    ];
    let steam = [
        (815.66, 230.96, true),
        (815.66, 309.681, false),
        (849.972, 260.543, true),
    ];
    for (device, samples) in [
        (&models::DUALSENSE, playstation(817.349).as_slice()),
        (&models::DUALSENSE_EDGE, &playstation(817.349)),
        (&models::DUALSHOCK_4, &playstation(808.0)),
        (&models::XBOX_360, &xbox),
        (&models::NINTENDO_SWITCH_PRO, &nintendo_switch_pro[..3]),
        (&models::NINTENDO_SWITCH_2_PRO, &nintendo_switch_pro),
        (&models::STEAM_CONTROLLER, &steam),
    ] {
        let geometry = SvgGeometry::from_line_art(controller_art(device).0).unwrap();
        for width in [300.0, 600.0, 900.0] {
            let image = geometry.prepare(palette, width, None).unwrap().handle();
            let iced_controls::render::image::Handle::Rgba {
                width: pixels_width,
                pixels,
                ..
            } = image
            else {
                panic!("预期RGBA")
            };
            let scale = width / geometry.bounds.width;
            for &(x, y, horizontal) in samples {
                let x = ((RASTER_PADDING + (x - geometry.bounds.x) * scale) * 2.0) as i32;
                let y = ((RASTER_PADDING + (y - geometry.bounds.y) * scale) * 2.0) as i32;
                let coverage: f32 = (-4..=4)
                    .map(|offset| {
                        let (x, y) = if horizontal {
                            (x + offset, y)
                        } else {
                            (x, y + offset)
                        };
                        pixels[((y as u32 * pixels_width + x as u32) * 4 + 3) as usize] as f32
                            / 255.0
                            / 2.0
                    })
                    .sum();
                assert!(
                    (coverage - 1.25).abs() < 0.1,
                    "{} 显示宽度{width}时纹理 ({x}, {y}) 的符号描边应为1.25px，实际{coverage}px",
                    device.id
                );
            }
        }
    }
}

#[test]
fn tilted_touchpad_halves_share_the_svg_axis_for_hits_and_highlights() {
    let geometry = SvgGeometry::from_line_art(controller_art(&models::STEAM_CONTROLLER).0).unwrap();
    let style = theme::controller_style(Palette::default());
    for (id, cx, direction) in [
        ("left_touchpad_outline", 465.0, 1.0),
        ("right_touchpad_outline", 735.0, -1.0),
    ] {
        let [left, right] = [HorizontalHalf::Left, HorizontalHalf::Right].map(|half| {
            geometry
                .shape(&[id.into()], Some(SvgRegion::Half(half)))
                .unwrap()
                .unwrap()
        });
        let center = Point::new(cx, 445.677);
        assert!(
            !left.contains(center) && right.contains(center),
            "{id} 中线归右半区"
        );
        assert!((right.bounds().center_y() - left.bounds().center_y()) * direction > 0.0);
        // 上下边缘靠近分界处的两点，在画布中线的同侧，在板内却分属两区。
        for width in [317.25, 633.5] {
            let images =
                [&left, &right].map(|shape| geometry.prepare(style, width, Some(shape)).unwrap());
            let (sin, cos) = (direction * 10_f32.to_radians()).sin_cos();
            for (i, x) in [(0, -16.0), (1, 16.0)] {
                let point = Point::new(cx + cos * x, center.y + sin * x);
                let (_, fill) = sample(&images[i], &geometry, point, width);
                assert_eq!(fill[3], style.selection_fill.into_rgba8()[3]);
                let (base, other) = sample(&images[1 - i], &geometry, point, width);
                assert_eq!(base, other, "{id} 底色不能越过分区中线");
            }
            for y in [-69.0, 69.0] {
                for (x, selected) in [(-6.0, 0), (6.0, 1)] {
                    let point = Point::new(cx + cos * x - sin * y, 445.677 + sin * x + cos * y);
                    for (i, shape) in [&left, &right].into_iter().enumerate() {
                        assert_eq!(shape.contains(point), i == selected, "{id} {point:?}");
                        assert_eq!(shape.contains_fill(point), i == selected, "{id} {point:?}");
                        let (base, highlighted) = sample(&images[i], &geometry, point, width);
                        assert_eq!(base != highlighted, i == selected, "{id} {point:?} {width}");
                    }
                }
            }
        }
    }
}

#[test]
fn touchpad_regions_follow_their_top_edges_without_changing_the_display() {
    let palette = theme::controller_style(Palette::default());
    for (device, outside_y, top_inside_y) in [
        (&models::DUALSENSE, 155.0, 164.0),
        (&models::DUALSENSE_EDGE, 170.0, 180.0),
        (&models::DUALSHOCK_4, 180.0, 190.0),
    ] {
        let (svg, _) = controller_art(device);
        let geometry = SvgGeometry::from_line_art(svg).unwrap();
        let original: String = std::str::from_utf8(svg)
            .unwrap()
            .lines()
            .filter(|line| !line.contains("id=\"touchpad_region\""))
            .map(|line| format!("{line}\n"))
            .collect();
        let original = SvgGeometry::from_line_art(original.as_bytes()).unwrap();
        assert_eq!(geometry.bounds, original.bounds);
        let image = geometry.prepare(palette, 600.0, None).unwrap().handle();
        let original_image = original.prepare(palette, 600.0, None).unwrap().handle();
        let (
            iced_controls::render::image::Handle::Rgba { pixels, .. },
            iced_controls::render::image::Handle::Rgba {
                pixels: original_pixels,
                ..
            },
        ) = (image, original_image)
        else {
            panic!("预期RGBA")
        };
        assert_eq!(pixels, original_pixels, "分区轮廓不能改变手柄底图");
        for (half, x, other_x) in [
            (HorizontalHalf::Left, 550.0, 650.0),
            (HorizontalHalf::Right, 650.0, 550.0),
        ] {
            let shape = geometry
                .shape(&["touchpad_region".into()], Some(SvgRegion::Half(half)))
                .unwrap()
                .unwrap();
            assert!(shape.contains(Point::new(x, 200.0)));
            assert!(
                shape.contains(Point::new(x, top_inside_y)),
                "上缘内不能漏掉填充"
            );
            assert!(
                !shape.contains(Point::new(x, outside_y)),
                "上缘外的横条不能属于触摸板"
            );
            assert!(
                !shape.contains(Point::new(other_x, 200.0)),
                "不能跨过左右分区中线"
            );
            for width in [317.25, 633.5] {
                let base = geometry.prepare(palette, width, None).unwrap().handle();
                let selected = geometry.prepare(palette, width, Some(&shape)).unwrap();
                assert_eq!(selected.handle().id(), base.id());
                let (before, after) =
                    sample(&selected, &geometry, Point::new(x, top_inside_y), width);
                assert!(after[3] > 0 && before != after, "选中半区上缘必须有高亮");
                for point in [Point::new(other_x, top_inside_y), Point::new(x, outside_y)] {
                    let (before, after) = sample(&selected, &geometry, point, width);
                    assert_eq!(before, after, "高亮不能跨越半区和上缘");
                }
            }
        }
    }
}

#[test]
fn shoulder_highlights_follow_the_controller_top_edge() {
    for (model, anchor, body) in [
        (&models::XBOX_360, [420.0, 151.0], [410.0, 169.0]),
        (&models::STEAM_CONTROLLER, [380.0, 164.0], [380.0, 178.0]),
        (&models::NINTENDO_SWITCH_PRO, [425.0, 161.0], [425.0, 173.0]),
        (
            &models::NINTENDO_SWITCH_2_PRO,
            [425.0, 161.0],
            [425.0, 173.0],
        ),
        (&models::DUALSENSE, [381.141, 172.060], [382.25, 180.75]),
        (&models::DUALSHOCK_4, [396.265, 175.46], [396.265, 182.8]),
        (
            &models::DUALSENSE_EDGE,
            [381.141, 172.060],
            [385.75, 180.25],
        ),
    ] {
        let geometry = SvgGeometry::from_line_art(controller_art(model).0).unwrap();
        for (id, right) in [("left_shoulder", false), ("right_shoulder", true)] {
            let shape = geometry.shape(&[id.into()], None).unwrap().unwrap();
            let point = |[x, y]: [f32; 2]| Point::new(if right { 1200.0 - x } else { x }, y);
            let inside = point(anchor);
            let body = point(body);
            assert!(shape.contains_fill(inside), "{model:?} {id} 丢失肩键区域");
            // 这些机身采样点落在真实上沿与旧的直线闭合边之间。
            assert!(!shape.contains_fill(body), "{model:?} {id} 的填充侵入机身");

            let style = theme::controller_style(Palette::default());
            let width = geometry.bounds.width;
            let image = geometry.prepare(style, width, Some(&shape)).unwrap();
            let (before, after) = sample(&image, &geometry, inside, width);
            assert_ne!(before, after, "{model:?} {id} 缺少选中高亮");
            // 机身采样往里移开描边宽度，检查内发光有无越界。
            let (before, after) = sample(&image, &geometry, body + Vector::new(0.0, 3.0), width);
            assert_eq!(before, after, "{model:?} {id}");
        }
    }
}

#[test]
fn joined_dpads_share_a_seamless_center_and_keep_their_outer_edges() {
    use GamepadButton::DpadDown;
    use GamepadButton::DpadLeft;
    use GamepadButton::DpadRight;
    use GamepadButton::DpadUp;

    let style = theme::controller_style(Palette::default());
    for (device, center, radius) in [
        (&models::NINTENDO_SWITCH_PRO, [505.0, 379.677], 47.5),
        (&models::NINTENDO_SWITCH_2_PRO, [505.0, 379.677], 47.5),
        (&models::XBOX_360, [505.0, 389.09], 50.1),
        (&models::STEAM_CONTROLLER, [385.22, 263.016], 51.98),
    ] {
        let builtin = Builtin::load(device, Touchpads::default()).unwrap();
        let geometry = &builtin.geometry;
        let center = Point::from(center);
        let directions = [
            (DpadUp, Vector::new(0.0, -1.0)),
            (DpadRight, Vector::new(1.0, 0.0)),
            (DpadDown, Vector::new(0.0, 1.0)),
            (DpadLeft, Vector::new(-1.0, 0.0)),
        ];
        let shapes = directions.map(|(button, _)| {
            builtin
                .controls
                .iter()
                .find(|c| c.selection == Selection::Button(button))
                .unwrap()
                .shape
                .as_ref()
                .unwrap()
        });
        // 中心、两条对角线及其两侧都只能选中一个方向。
        for x in -15..=15 {
            for y in -15..=15 {
                let point = center + Vector::new(x as f32, y as f32);
                assert_eq!(
                    shapes.iter().filter(|s| s.contains(point)).count(),
                    1,
                    "{} {point:?}",
                    device.id
                );
            }
        }
        let width = geometry.bounds.width;
        let outline = geometry
            .shape(&["dpad_outline".into()], None)
            .unwrap()
            .unwrap();
        let whole = geometry.prepare(style, width, Some(&outline)).unwrap();
        for (shape, (button, axis)) in shapes.into_iter().zip(directions) {
            let image = geometry.prepare(style, width, Some(shape)).unwrap();
            let pixels = |p| sample(&image, geometry, p, width);
            for (other, direction) in directions {
                // 避开键帽上的方向箭头，检查中心和外臂的底色。
                for distance in [6.0, 24.0] {
                    let point = center + direction * distance;
                    assert_eq!(shape.contains(point), button == other);
                    assert_eq!(shape.contains_fill(point), button == other);
                    let (before, after) = pixels(point);
                    assert_eq!(
                        before != after,
                        button == other,
                        "{} {button:?} {point:?}",
                        device.id
                    );
                }
                // 原井字线和隐形分界都不能出现在底图上。
                for distance in [15.0, 16.5] {
                    assert_eq!(pixels(center + direction * distance).0[3], 0);
                }
            }
            let diagonal = center + axis * 5.0 + Vector::new(axis.y, -axis.x) * 5.0;
            let (before, after) = pixels(diagonal);
            assert_eq!(before[3], 0);
            assert!(
                after[3] <= sample(&whole, geometry, diagonal, width).1[3],
                "{} {button:?} 分界处不应叠加描边或内发光 {after:?}",
                device.id
            );
            for distance in [radius, radius - 5.0] {
                let (before, after) = pixels(center + axis * distance);
                assert_ne!(
                    before, after,
                    "{} {button:?} 外缘缺少描边或内发光",
                    device.id
                );
            }
            // 键帽外的对角空隙和外圈仍不可选。
            for offset in [
                Vector::new(-30.0, -30.0),
                Vector::new(30.0, -30.0),
                Vector::new(-30.0, 30.0),
                Vector::new(30.0, 30.0),
                axis * (radius + 3.0),
            ] {
                let point = center + offset;
                assert!(!shape.contains(point));
                let (before, after) = pixels(point);
                assert_eq!(before, after);
            }
        }
    }
}
