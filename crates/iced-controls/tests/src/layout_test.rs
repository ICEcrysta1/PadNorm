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
            drag_handle: Color::WHITE,
            panel: Color::BLACK,
            ..Style::default()
        };
        style.dimensions.scrollbar_width = width as f32;
        style.dimensions.list_padding = padding as f32;
        style.dimensions.property_padding = padding as f32;
        for mut panel in [
            list_panel::<()>(style, None, space().height(200)),
            property_panel(style, None, space().height(200), space().height(0)),
        ] {
            let mut tree = Tree::new(&panel);
            let node = panel.as_widget_mut().layout(
                &mut tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, viewport.size()),
            );
            renderer.reset(viewport);
            panel.as_widget().draw(
                &tree,
                &mut renderer,
                &Theme::Dark,
                &renderer::Style::default(),
                Layout::new(&node),
                mouse::Cursor::Unavailable,
                &viewport,
            );
            let pixels = renderer.screenshot(Size::new(100, 100), 1.0, Color::BLACK);
            let rows = pixels.as_chunks::<4>().0.as_chunks::<100>().0;
            let row = &rows[20];
            let left = row.iter().position(|p| p[0] > 0).unwrap();
            let end = row.iter().rposition(|p| p[0] > 0).unwrap() + 1;
            let top = rows.iter().position(|row| row[left][0] > 0).unwrap();
            assert_eq!(end - left, width);
            assert_eq!(left - (100 - padding), 100 - end);
            assert_eq!(top, 100 - end);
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
        control: Color::WHITE,
        control_outline: Color::WHITE,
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
    let full = [true; 3];
    let only_child = [false, true, false];
    type Step = (Point, mouse::Event, Option<bool>, [bool; 3]);
    let mut check = |mut view: Element<'_, bool>, steps: &[Step]| {
        let mut tree = Tree::new(&view);
        let node = view.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, viewport.size()),
        );
        let layout = Layout::new(&node);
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
            let lit = [80, 155, 158].map(|x: usize| pixels[(16 * 160 + x) * 4] > 128);
            assert_eq!(lit, lights, "{event:?} {point:?}");
        }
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
        (body, press, Some(false), full),
        (child, press, Some(true), only_child),
        (edge, press, Some(false), full),
    ];
    check(section(icon().on_press(true).into()), &direct);
    check(entry(icon().on_press_with(|| true).into()), &direct);
    check(
        entry(crate::toggle::view(style, false, Some(true))),
        &direct,
    );
    check(entry(icon().into()), &[(child, press, None, [false; 3])]);

    let menu = || {
        crate::popup::panel(style, button::compact(style, space()), true, |_| {
            space().width(40).height(20)
        })
    };
    let navigation = |selected| {
        button::navigation(
            style,
            selected,
            space().width(16).height(16),
            "A",
            Some(menu()),
        )
    };
    let menu_steps = |selected| {
        [
            (body, hover(body), None, full),
            (child, hover(child), None, only_child),
            (child, press, None, only_child),
            (child, release, None, only_child),
            // 菜单未关闭时，移回正文仍只亮触发按钮。点菜单外关闭后恢复父行。
            (outside, hover(outside), None, only_child),
            (body, hover(body), None, only_child),
            (body, press, None, full),
            (outside, hover(outside), None, [selected; 3]),
        ]
    };
    check(section(menu()), &menu_steps(false));
    check(
        navigation(false).on_release(false).into(),
        &menu_steps(false),
    );
    check(navigation(true).into(), &menu_steps(true));

    let mut nav = View::new(
        navigation(false).on_release(false).into(),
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
