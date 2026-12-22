use std::time::Duration;

use iced::advanced::clipboard;
use iced::advanced::renderer::Headless;
use iced::time::Instant;
use iced::window::RedrawRequest::NextFrame;
use iced::window::RedrawRequest::Wait;

use super::*;
use crate::style::Easing;
use crate::tests::headless_renderer;

#[test]
#[ignore = "需要 GPU 测量滚动滑块与内容、面板边缘的距离"]
fn panel_scroll_matches_top_and_side_margins() {
    let mut renderer = headless_renderer();
    let viewport = Rectangle::with_size(Size::new(100.0, 100.0));
    for (padding, width) in [(16, 4), (12, 4), (16, 6)] {
        let mut style = Style {
            outline: Color::WHITE,
            panel: Color::BLACK,
            ..Style::default()
        };
        style.dimensions.scrollbar_width = width as f32;
        style.dimensions.list_padding = padding as f32;
        style.dimensions.property_padding = padding as f32;
        for (mut panel, bottom) in [
            (
                list_panel::<()>(style, None, space().height(200)),
                (padding - width) / 2,
            ),
            // 属性栏底部还有固定操作区的内距。
            (
                property_panel(style, None, space().height(200), space().height(0)),
                padding,
            ),
        ] {
            let mut tree = Tree::new(&panel);
            let node = panel.as_widget_mut().layout(
                &mut tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, viewport.size()),
            );
            let draw = |panel: &Element<'_, ()>, tree: &Tree, renderer: &mut Renderer| {
                renderer.reset(viewport);
                panel.as_widget().draw(
                    tree,
                    renderer,
                    &Theme::Dark,
                    &renderer::Style::default(),
                    Layout::new(&node),
                    mouse::Cursor::Unavailable,
                    &viewport,
                );
                renderer.screenshot(Size::new(100, 100), 1.0, Color::BLACK)
            };
            let pixels = draw(&panel, &tree, &mut renderer);
            let rows = pixels.as_chunks::<4>().0.as_chunks::<100>().0;
            let row = &rows[20];
            let left = row.iter().position(|p| p[0] > 0).unwrap();
            let end = row.iter().rposition(|p| p[0] > 0).unwrap() + 1;
            let top = rows.iter().position(|row| row[left][0] > 0).unwrap();
            assert_eq!(end - left, width);
            assert_eq!(left - (100 - padding), 100 - end);
            assert_eq!(top, 100 - end);
            panel.as_widget_mut().update(
                &mut tree,
                &Event::Mouse(mouse::Event::WheelScrolled {
                    delta: mouse::ScrollDelta::Lines { x: 0.0, y: -100.0 },
                }),
                Layout::new(&node),
                mouse::Cursor::Available(viewport.center()),
                &renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut Vec::new()),
                &viewport,
            );
            let pixels = draw(&panel, &tree, &mut renderer);
            let rows = pixels.as_chunks::<4>().0.as_chunks::<100>().0;
            assert_eq!(
                rows.iter().rev().position(|row| row[left][0] > 0),
                Some(bottom)
            );
        }
    }
}

#[test]
#[ignore = "需要 GPU 验证整行与内嵌按钮的悬浮和点击"]
fn nested_actions_keep_the_full_row_highlight_and_take_priority() {
    use crate::button;
    use crate::tests::View;

    let mut renderer = headless_renderer();
    let mut style = Style {
        foreground: Color::WHITE,
        foreground_secondary: Color::BLACK,
        ..Style::default()
    };
    style.dimensions.compact_spacing = 4.0;
    style.popup_transition.duration = Duration::ZERO;
    let viewport = Rectangle::with_size(Size::new(160.0, 64.0));
    let body = Point::new(80.0, 16.0);
    let child = Point::new(144.0, 16.0);
    let edge = Point::new(158.0, 16.0);
    let outside = Point::new(80.0, 48.0);
    let press = mouse::Event::ButtonPressed(mouse::Button::Left);
    let release = mouse::Event::ButtonReleased(mouse::Button::Left);
    let hover = |position| mouse::Event::CursorMoved { position };
    let hover_row = [style.control_hover; 3];
    let selected_row = [style.control; 3];
    let child_hover = [style.control_hover, style.control, style.control_hover];
    let selected_child = [
        style.control,
        iced::theme::palette::mix(style.control, style.foreground, 0.01),
        style.control,
    ];
    let off = [Color::BLACK; 3];
    type Step = (Point, mouse::Event, Option<bool>, [Color; 3]);
    let mut check = |mut view: Element<'_, bool>, steps: &[Step]| {
        let mut tree = Tree::new(&view);
        let node = view.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, viewport.size()),
        );
        let layout = Layout::new(&node);
        let mut previous = None;
        let mut frames = Vec::new();
        for &(point, event, expected, lights) in steps {
            let event = Event::Mouse(event);
            let cursor = mouse::Cursor::Available(point);
            let mut messages = Vec::new();
            let mut shell = Shell::new(&mut messages);
            if let Some(mut overlay) =
                view.as_widget_mut()
                    .overlay(&mut tree, layout, &renderer, &viewport, Vector::ZERO)
            {
                let menu = overlay.as_overlay_mut();
                let panel = menu.layout(&renderer, viewport.size());
                menu.update(
                    &event,
                    Layout::new(&panel),
                    cursor,
                    &renderer,
                    &mut clipboard::Null,
                    &mut shell,
                );
            }
            if !shell.is_event_captured() {
                view.as_widget_mut().update(
                    &mut tree,
                    &event,
                    layout,
                    cursor,
                    &renderer,
                    &mut clipboard::Null,
                    &mut shell,
                    &viewport,
                );
            }
            if matches!(event, Event::Mouse(mouse::Event::CursorMoved { .. }))
                && previous.is_some_and(|last| last != lights)
            {
                assert_eq!(shell.redraw_request(), NextFrame, "{event:?} {point:?}");
            }
            previous = Some(lights);
            assert_eq!(messages, expected.as_slice(), "{event:?} {point:?}");
            renderer.reset(viewport);
            view.as_widget().draw(
                &tree,
                &mut renderer,
                &Theme::Dark,
                &renderer::Style::default(),
                layout,
                cursor,
                &viewport,
            );
            let pixels = renderer.screenshot(Size::new(160, 64), 1.0, Color::BLACK);
            // 正文、子按钮右边缘和父行最右留白应分别遵循各自的命中状态。
            let colors = [80, 155, 158].map(|x| pixels.as_chunks::<4>().0[16 * 160 + x]);
            // GPU 将线性颜色写回 sRGB 时，通道取整可能相差一级。
            let expected = lights.map(Color::into_rgba8);
            assert!(
                colors
                    .as_flattened()
                    .iter()
                    .zip(expected.as_flattened())
                    .all(|(a, b)| a.abs_diff(*b) <= 1),
                "{event:?} {point:?}: {colors:?} != {expected:?}"
            );
            frames.push(pixels);
        }
        frames
    };
    let section =
        |action| collapsible(style, "A", None, false, Some(action), || space().into()).into();
    let entry = |action: Element<'static, bool>| {
        button::list_entry(
            style,
            false,
            row![space().width(Fill), action].height(24).align_y(Center),
        )
        .padding(4)
        .on_press(false)
        .into()
    };
    let icon = || button::compact(style, space());
    let direct = [
        (body, press, Some(false), hover_row),
        (child, press, Some(true), child_hover),
        (edge, press, Some(false), hover_row),
    ];
    check(section(icon().on_press(true).into()), &direct);
    check(entry(icon().on_press_with(|| true).into()), &direct);

    // 停用行仅弱化内容。悬浮保持正常底色，选中恢复完整亮度。
    let muted = |selected| {
        let colors = Style {
            foreground_secondary: Color::WHITE,
            ..style
        };
        let icon = crate::graphics::operation_icon(
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40"><rect width="40" height="40"/></svg>"#,
            40, None,
        );
        button::icon_entry(
            colors,
            selected,
            icon,
            "M",
            caption(colors, "M"),
            button::IconEntryKind::Muted,
        )
        .on_press(false)
        .into()
    };
    let inactive = check(
        muted(false),
        &[
            (outside, hover(outside), None, off),
            (body, hover(body), None, hover_row),
            (body, press, Some(false), hover_row),
        ],
    );
    let selected = check(muted(true), &[(body, hover(body), None, selected_row)]);
    let icon_red = |frame: &[u8]| frame[(16 * 160 + 16) * 4];
    for (frame, background) in
        inactive
            .iter()
            .zip([Color::BLACK, style.control_hover, style.control_hover])
    {
        let expected = ((1.0 + background.r) * 0.5 * 255.0).round() as u8;
        assert!(icon_red(frame).abs_diff(expected) <= 1);
    }
    assert_eq!(icon_red(&selected[0]), 255);
    // 开关独占点击，指针在正文和开关之间移动时，设备名与整卡底色都不变。
    for selected in [false, true] {
        let device = button::switch_entry(
            style,
            selected,
            "A",
            Some(space().height(8).into()),
            Some(crate::toggle::view(style, false, Some(true))),
        )
        .padding(4)
        .on_press(false);
        let bg = if selected {
            style.control
        } else {
            style.control_hover
        };
        let over_switch = [bg, style.outline, bg];
        let frames = check(
            device.into(),
            &[
                (body, hover(body), None, [bg, style.outline_secondary, bg]),
                (child, hover(child), None, over_switch),
                (child, press, Some(true), over_switch),
                (child, release, None, over_switch),
            ],
        );
        let (body_rows, _) = frames[0].as_chunks::<{ 160 * 4 }>();
        for frame in &frames[1..] {
            let (rows, _) = frame.as_chunks::<{ 160 * 4 }>();
            assert!(
                body_rows
                    .iter()
                    .zip(rows)
                    .all(|(a, b)| a[..120 * 4] == b[..120 * 4]),
                "设备卡片随开关变色，selected={selected}"
            );
        }
    }
    check(entry(icon().into()), &[(child, press, None, hover_row)]);

    let menu = || {
        crate::popup::panel(style, button::compact(style, space()), true, |_| {
            space().width(40).height(20)
        })
    };
    let navigation = |selected, action| {
        button::navigation(
            style,
            selected,
            space().width(16).height(16),
            "A",
            Some(action),
        )
    };
    // 禁用的子按钮也不能点穿或清除父行选中态。
    check(
        navigation(true, icon().into()).into(),
        &[
            (body, hover(body), None, selected_row),
            (child, hover(child), None, selected_row),
            (child, press, None, selected_row),
            (outside, hover(outside), None, selected_row),
        ],
    );
    let menu_steps = |selected| {
        let full = if selected { selected_row } else { hover_row };
        let trigger = if selected {
            selected_child
        } else {
            child_hover
        };
        [
            (body, hover(body), None, full),
            (child, hover(child), None, trigger),
            (child, press, None, trigger),
            (child, release, None, trigger),
            // 菜单展开期间，移出父行或移回正文都保留底色与行尾高亮。
            (outside, hover(outside), None, trigger),
            (body, hover(body), None, trigger),
            (body, press, None, full),
            (
                outside,
                hover(outside),
                None,
                if selected { selected_row } else { off },
            ),
        ]
    };
    check(section(menu()), &menu_steps(false));
    check(
        navigation(false, menu()).on_release(false).into(),
        &menu_steps(false),
    );
    check(navigation(true, menu()).into(), &menu_steps(true));

    let mut nav = View::new(
        navigation(false, menu()).on_release(false).into(),
        &renderer,
        viewport.size(),
        Point::ORIGIN,
    );
    // 从正文按下后移到菜单松开，既不激活导航，也不打开菜单。
    for (point, event, expected) in [
        (body, press, None),
        (child, hover(child), None),
        (child, release, None),
        (body, press, None),
        (body, release, Some(false)),
    ] {
        assert_eq!(
            nav.update(&renderer, Event::Mouse(event), point).0,
            expected.as_slice()
        );
    }
    assert!(nav.overlay(&renderer).is_none());
}

#[test]
#[ignore = "需要 GPU 的折叠分组重排回归"]
fn collapse_reverses_without_jumping_or_leaving_a_gap() {
    let renderer = headless_renderer();
    let viewport = Rectangle::with_size(Size::new(200.0, 200.0));
    let limits = layout::Limits::new(Size::ZERO, viewport.size());
    let start = Instant::now();
    let mut tree = Tree::empty();
    let mut a = Expansion::default();
    let mut b = Expansion::default();
    let mut frame = |title: &'static str, expanded, ms, duration| {
        let section = if title == "A" { &mut a } else { &mut b };
        if section.is_expanded() != expanded {
            section.toggle();
        }
        let mut style = Style::default();
        style.dimensions.section_spacing = 2.0;
        style.collapse_transition.duration = Duration::from_millis(duration);
        style.collapse_transition.easing = Easing::Linear;
        let mut view: Element<'_, ()> = collapsible(style, title, &*section, (), None, || {
            space().height(98).into()
        })
        .into();
        tree.diff(&view);
        let redraw = Event::Window(window::Event::RedrawRequested(
            start + Duration::from_millis(ms),
        ));
        // 同一帧允许重排一次。重排后仍需请求下一帧，终帧必须停止。
        for _ in 0..2 {
            let node = view.as_widget_mut().layout(&mut tree, &renderer, &limits);
            let mut messages = Vec::new();
            let mut shell = Shell::new(&mut messages);
            view.as_widget_mut().update(
                &mut tree,
                &redraw,
                Layout::new(&node),
                mouse::Cursor::Unavailable,
                &renderer,
                &mut clipboard::Null,
                &mut shell,
                &viewport,
            );
            if !shell.is_layout_invalid() {
                let body = Layout::new(&node).child(1);
                // 下沿跟随分组移动，收起一半时子项也已上移一半。
                if let Some(child) = body.children().next() {
                    assert_eq!(child.bounds().height, 98.0);
                    assert_eq!(
                        child.bounds().y + 98.0,
                        body.bounds().y + body.bounds().height
                    );
                }
                assert_eq!(node.children()[0].size().height, style.text_line_height);
                return (body.bounds().height, shell.redraw_request());
            }
        }
        panic!("同一帧重复触发折叠重排");
    };

    assert_eq!(frame("A", true, 0, 200), (100.0, Wait));
    assert_eq!(frame("A", false, 0, 200), (100.0, NextFrame));
    assert_eq!(frame("A", false, 100, 200), (50.0, NextFrame));
    assert_eq!(frame("A", true, 100, 200), (50.0, NextFrame));
    assert_eq!(frame("A", true, 300, 200), (100.0, Wait));
    assert_eq!(frame("A", false, 300, 200), (100.0, NextFrame));
    assert_eq!(frame("A", false, 500, 200), (0.0, Wait));
    assert_eq!(frame("A", true, 500, 200), (0.0, NextFrame));
    assert_eq!(frame("A", true, 600, 200), (50.0, NextFrame));
    assert_eq!(frame("B", true, 600, 200), (100.0, Wait));
    assert_eq!(frame("A", true, 600, 200), (50.0, NextFrame));
    assert_eq!(frame("A", false, 600, 0), (0.0, Wait));
}
