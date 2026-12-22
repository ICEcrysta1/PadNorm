use std::cell::Cell;

use iced::Color;
use iced::Rectangle;
use iced::advanced::Layout;
use iced::advanced::Shell;
use iced::advanced::clipboard;
use iced::advanced::overlay;
use iced::advanced::renderer;
use iced::advanced::renderer::Headless;
use iced::keyboard;
use iced::time::Instant;
use iced::window;

use super::*;
use crate::graphics::embedded_svg;
use crate::layout::space;
use crate::style::Dimensions;
use crate::tests::View;
use crate::tests::headless_renderer;

#[test]
fn dropdown_distinguishes_hover_open_and_disabled() {
    use button::Status;

    let palette = Style {
        foreground: Color::WHITE,
        foreground_secondary: Color::BLACK,
        ..Style::default()
    };
    let control = Some(palette.control);
    let normal = Some(palette.outline_secondary);
    let bright = palette.foreground;
    let dim = palette.foreground_secondary;
    for (status, fill, outline, text) in [
        (Status::Idle, None, normal, dim),
        (Status::Hovered, control, normal, bright),
        (Status::Selected, control, Some(palette.outline), bright),
        (Status::Disabled, Some(palette.background), None, dim),
    ] {
        let style = trigger_style(palette, status);
        assert_eq!(style.background, fill.map(Into::into));
        assert_eq!(
            (style.border.width > 0.0).then_some(style.border.color),
            outline
        );
        assert_eq!(style.text_color, text);
    }
}

#[test]
fn name_navigation_matches_all_ui_scripts_and_prefers_exact_keys() {
    let labels = ["Dark", "Dunkel", "Défaut", "ダーク", "다크", "动态", "動態"].map(str::to_owned);
    let mut current = None;
    for index in (0..labels.len()).chain(std::iter::once(0)) {
        current = next_match(&labels, current, "D");
        assert_eq!(current, Some(index), "{}", labels[index]);
    }
    assert_eq!(next_match(&labels, None, "动"), Some(5));
    assert_eq!(next_match(&labels, None, "ダ"), Some(3));
    assert_eq!(next_match(&labels, None, "다"), Some(4));
    assert_eq!(next_match(&labels, None, "z"), None);
    assert_eq!(next_match(&labels, None, ""), None);
    assert_eq!(next_match(&[], None, "d"), None);
    let keys = ["Delete", "D", "Down", ";"].map(str::to_owned);
    assert_eq!(next_match(&keys, None, "d"), Some(1));
    assert_eq!(next_match(&keys, Some(1), "d"), Some(1));
    assert_eq!(next_match(&keys, None, ";"), Some(3));
    assert_eq!(next_match(&keys, None, "\u{e000}"), None);
}

#[test]
fn menu_focus_follows_the_option_and_expires_when_removed() {
    let menu = |options: [u8; 2]| Menu {
        content: space().into(),
        labels: vec!["同名".into(); 2],
        selected: None,
        options: options.into(),
        focus: Rc::default(),
        on_select: Rc::new(std::convert::identity),
    };
    let mut tree = widget::Tree::new(Element::new(menu([1, 2])));
    *tree.state.downcast_mut::<Option<u8>>() = Some(2);
    for (options, expected) in [([2, 1], Some(0)), ([3, 1], None), ([1, 2], None)] {
        let next = menu(options);
        let focus = next.focus.clone();
        tree.diff(Element::new(next));
        assert_eq!(focus.get(), expected);
    }
}

fn key_pressed(key: keyboard::Key) -> Event {
    Event::Keyboard(keyboard::Event::KeyPressed {
        modified_key: key.clone(),
        key,
        physical_key: keyboard::key::Physical::Unidentified(
            keyboard::key::NativeCode::Unidentified,
        ),
        location: keyboard::Location::Standard,
        modifiers: keyboard::Modifiers::empty(),
        text: None,
        repeat: false,
    })
}

#[test]
#[ignore = "需要 GPU 的下拉图标尺寸回归"]
fn closed_icon_selector_builds_only_the_selected_label_and_icon() {
    let labels = Cell::new(0);
    let icons = Cell::new(0);
    let icon = embedded_svg(
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"><path d="M0 0h1v1z"/></svg>"#,
    );
    let style = Style {
        dimensions: Dimensions {
            icon_size: 19,
            ..Dimensions::default()
        },
        ..Style::default()
    };
    let menu = with_icon(
        style,
        &[1, 2, 3],
        Some(2),
        Some(std::convert::identity),
        |option| {
            assert_eq!(*option, 2);
            labels.set(labels.get() + 1);
            option.to_string()
        },
        |option| {
            assert_eq!(option, 2);
            icons.set(icons.get() + 1);
            Icon::Svg(icon.clone())
        },
    );
    let mut tree = widget::Tree::new(&menu);
    tree.diff(&menu);
    let renderer = headless_renderer();
    let view = View::new(menu, &renderer, Size::new(320.0, 240.0), Point::ORIGIN);
    assert_eq!(labels.get(), 1);
    assert_eq!(icons.get(), 1);
    assert_eq!(
        view.node.children()[0].children()[0].size(),
        Size::new(19.0, 19.0)
    );
}

#[test]
fn dropdown_follows_horizontal_pane_scroll_but_keeps_vertical_limits() {
    let size = Size::new(600.0, 240.0);
    let mut style = Style::default();
    style.dimensions.select_menu_bounds = Some(Rectangle::new(
        Point::new(720.0, 40.0),
        Size::new(300.0, 160.0),
    ));
    let renderer = iced::executor::Default::new()
        .unwrap()
        .block_on(<Renderer as Headless>::new(
            style.font,
            style.text_size.into(),
            Some("tiny-skia"),
        ))
        .unwrap();
    let control = view(
        style,
        &(0..30).collect::<Vec<_>>(),
        Some(0),
        Some(std::convert::identity),
        ToString::to_string,
    );
    // 外层向右滚动 444，面板内容向下滚动 240，触发器落在 (276, 60)。
    let content = iced::widget::pin(container(control).width(300))
        .position(Point::new(720.0, 300.0))
        .width(1044)
        .height(480);
    let pane = scrollable(content).width(1044).height(240).anchor_bottom();
    let grid = scrollable(pane).horizontal().anchor_right();
    let mut root = View::new(grid.into(), &renderer, size, Point::ORIGIN);
    for event in [
        mouse::Event::ButtonPressed(mouse::Button::Left),
        mouse::Event::ButtonReleased(mouse::Button::Left),
    ] {
        root.update(&renderer, Event::Mouse(event), Point::new(400.0, 75.0));
    }
    let mut overlay = root.overlay(&renderer).unwrap();
    let bounds = overlay.as_overlay_mut().layout(&renderer, size).bounds();
    assert_eq!((bounds.x, bounds.width), (276.0, 300.0));
    assert_eq!(bounds.y + bounds.height, 200.0);
}

#[test]
#[ignore = "需要 GPU 的下拉菜单边界回归"]
fn long_menu_fits_the_panel_and_responds_to_window_clipping() {
    let renderer = headless_renderer();
    let size = Size::new(320.0, 240.0);
    let mut style = Style::default();
    let area = Rectangle::new(Point::new(40.0, 50.0), Size::new(180.0, 160.0));
    style.dimensions.select_menu_bounds = Some(area);
    let options: Vec<_> = (0..30).collect();
    for (y, down) in [(60.0, true), (110.0, true), (170.0, false)] {
        let control = view(
            style,
            &options,
            Some(0),
            Some(std::convert::identity),
            ToString::to_string,
        );
        let mut root = View::new(
            container(control).width(200).into(),
            &renderer,
            size,
            Point::new(35.0, y),
        );
        let trigger = root.node.bounds();
        for event in [
            mouse::Event::ButtonPressed(mouse::Button::Left),
            mouse::Event::ButtonReleased(mouse::Button::Left),
        ] {
            root.update(&renderer, Event::Mouse(event), trigger.center());
        }
        let mut overlay = root.overlay(&renderer).unwrap();
        let menu = overlay.as_overlay_mut();
        let bounds = menu.layout(&renderer, size).bounds();
        assert_eq!((bounds.x, bounds.width), (area.x, area.width));
        if down {
            assert_eq!(bounds.y, trigger.y + trigger.height);
            assert_eq!(bounds.y + bounds.height, area.y + area.height);
        } else {
            assert_eq!(bounds.y, area.y);
            assert_eq!(bounds.y + bounds.height, trigger.y);
        }
        let small = menu.layout(&renderer, Size::new(200.0, 190.0)).bounds();
        assert_eq!(small.x + small.width, 200.0);
        assert!(small.y >= area.y && small.y + small.height <= 190.0);
    }
}

#[test]
#[ignore = "需要 GPU 的下拉选择事件回归"]
fn command_wheel_and_menu_click_send_values_to_the_caller() {
    let mut renderer = headless_renderer();
    let size = Size::new(320.0, 240.0);
    let origin = Point::new(20.0, 20.0);
    let builds = Cell::new(0);
    let control = dropdown(
        Style {
            background: Color::WHITE,
            outline_secondary: Color::WHITE,
            outline: Color::BLACK,
            radius: 12.0.into(),
            dimensions: Dimensions {
                select_scrollbar_spacing: 4.0,
                ..Dimensions::default()
            },
            control: Color::WHITE,
            ..Style::default()
        },
        &[10_u8, 20, 30],
        Some(20),
        std::convert::identity,
        |_| button::raw(space().width(100).height(30)).padding(Padding::ZERO),
        |option| {
            builds.set(builds.get() + 1);
            (
                option.to_string(),
                button::raw(space().height(20))
                    .width(Fill)
                    .padding(Padding::ZERO),
            )
        },
    );
    let mut view = View::new(control, &renderer, size, origin);
    let trigger = view.node.bounds().center();
    let wheel = |y| {
        Event::Mouse(mouse::Event::WheelScrolled {
            delta: mouse::ScrollDelta::Lines { x: 0.0, y },
        })
    };
    assert_eq!(
        view.update(&renderer, wheel(-1.0), trigger),
        (vec![], false)
    );
    view.update(
        &renderer,
        Event::Keyboard(keyboard::Event::ModifiersChanged(
            keyboard::Modifiers::COMMAND,
        )),
        trigger,
    );
    assert_eq!(
        view.update(&renderer, wheel(-1.0), trigger),
        (vec![30], true)
    );
    assert_eq!(
        view.update(&renderer, wheel(1.0), trigger),
        (vec![10], true)
    );
    assert_eq!(
        view.update(&renderer, wheel(-1.0), Point::new(250.0, 30.0)),
        (vec![], false)
    );
    assert_eq!(builds.get(), 0);
    assert!(view.overlay(&renderer).is_none());

    let click = [
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
    ];
    assert_eq!(
        view.update(&renderer, click[0].clone(), trigger),
        (vec![], true)
    );
    assert!(
        view.overlay(&renderer).is_some(),
        "按下触发器应立即打开下拉"
    );
    assert_eq!(
        view.update(&renderer, click[1].clone(), trigger),
        (vec![], false)
    );
    {
        let mut overlay = view.overlay(&renderer).expect("松开触发器应保持下拉展开");
        let menu = overlay.as_overlay_mut();
        // 给菜单留 55px，三条 20px 的选项会触发滚动条。
        let node = menu.layout(&renderer, Size::new(size.width, 105.0));
        let opened = Instant::now();
        let duration = Style::default().popup_transition.duration;
        let frame =
            |menu: &mut dyn overlay::Overlay<u8, Theme, Renderer>, renderer: &Renderer, now| {
                menu.update(
                    &Event::Window(window::Event::RedrawRequested(now)),
                    Layout::new(&node),
                    mouse::Cursor::Unavailable,
                    renderer,
                    &mut clipboard::Null,
                    &mut Shell::new(&mut Vec::new()),
                );
            };
        let snapshot = |menu: &dyn overlay::Overlay<u8, Theme, Renderer>,
                        renderer: &mut Renderer| {
            renderer.reset(Rectangle::with_size(size));
            menu.draw(
                renderer,
                &Theme::Dark,
                &renderer::Style::default(),
                Layout::new(&node),
                mouse::Cursor::Unavailable,
            );
            Headless::screenshot(renderer, Size::new(320, 240), 1.0, Color::BLACK)
        };
        let corner = node.bounds();
        let pixel = |pixels: &[u8], x: usize, y: usize| {
            pixels.as_chunks::<4>().0[(corner.y as usize + y) * 320 + corner.x as usize + x][0]
        };
        frame(menu, &renderer, opened);
        frame(menu, &renderer, opened + duration / 5);
        let opening = snapshot(menu, &mut renderer);
        assert!((1..255).contains(&pixel(&opening, 10, 8)));
        assert_eq!(pixel(&opening, 10, 45), 0);
        assert_eq!(
            menu.mouse_interaction(
                Layout::new(&node),
                mouse::Cursor::Available(Point::new(corner.x + 10.0, corner.y + 45.0)),
                &renderer,
            ),
            mouse::Interaction::None,
        );
        frame(menu, &renderer, opened + duration);
        assert_eq!(builds.get(), 3);
        let pixels = snapshot(menu, &mut renderer);
        assert_eq!(pixel(&pixels, 2, 2), 255);
        assert_eq!(pixel(&pixels, 2, corner.height as usize - 3), 0);
        assert_eq!(pixel(&pixels, 8, 6), 255);
        let right = corner.width as usize;
        let inner_edge = right - 1;
        let thumb_end = inner_edge - 4;
        let thumb_start = thumb_end - 4;
        assert_eq!(pixel(&pixels, thumb_start + 2, 4), 255);
        assert!(pixel(&pixels, thumb_start + 2, 5) < 128);
        assert_eq!(pixel(&pixels, thumb_start + 2, 7), 0);
        assert_eq!(pixel(&pixels, thumb_start - 1, 14), 255);
        assert_eq!(pixel(&pixels, thumb_start, 14), 0);
        assert_eq!(pixel(&pixels, thumb_end - 1, 14), 0);
        assert_eq!(pixel(&pixels, thumb_end, 14), 255);
        // 输入只定位，不提交；离屏选项必须滚入可见区，随后还能跳回首项。
        for (input, at_bottom) in [("3", true), ("1", false)] {
            let mut messages = Vec::new();
            let mut shell = Shell::new(&mut messages);
            menu.update(
                &key_pressed(keyboard::Key::Character(input.into())),
                Layout::new(&node),
                mouse::Cursor::Unavailable,
                &renderer,
                &mut clipboard::Null,
                &mut shell,
            );
            assert!(shell.is_event_captured());
            assert!(messages.is_empty());
            let pixels = snapshot(menu, &mut renderer);
            assert_eq!(
                pixel(&pixels, thumb_start + 2, 7),
                if at_bottom { 255 } else { 0 }
            );
        }
        let scroll = Layout::new(&node)
            .children()
            .next()
            .expect("下拉必须布局滚动区");
        let viewport = scroll.bounds();
        let row = scroll
            .children()
            .next()
            .unwrap()
            .children()
            .next()
            .expect("下拉必须布局首项")
            .bounds();
        // 首项仍紧贴原来的圆角内边距。额外留白只用于滑块。
        let option_inset = 12.0 - 11.0 * std::f32::consts::FRAC_1_SQRT_2;
        assert!((row.y - corner.y - option_inset).abs() < 0.01);
        // 滑块距离选项边缘以及外框描边内缘都应是 4px。
        assert!((row.x + row.width - corner.x - (thumb_start - 4) as f32).abs() < 0.01);
        let mut messages = Vec::new();
        let thumb_x = corner.x + thumb_start as f32 + 2.0;
        let start = Point::new(thumb_x, corner.y + 10.0);
        let end = Point::new(thumb_x, corner.y + corner.height - 5.0);
        for (event, cursor) in [
            (click[0].clone(), start),
            (
                Event::Mouse(mouse::Event::CursorMoved { position: end }),
                end,
            ),
            (click[1].clone(), end),
        ] {
            menu.update(
                &event,
                Layout::new(&node),
                mouse::Cursor::Available(cursor),
                &renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut messages),
            );
        }
        let pixels = snapshot(menu, &mut renderer);
        let bottom = corner.height as usize - 5;
        assert_eq!(pixel(&pixels, thumb_start + 2, bottom - 3), 0);
        assert_eq!(pixel(&pixels, thumb_start + 2, bottom), 255);

        let last_option = Point::new(row.center().x, viewport.y + viewport.height - 8.0);
        assert!(messages.is_empty(), "拖动滚动条不应选中菜单项");
        for event in &click {
            let mut shell = Shell::new(&mut messages);
            menu.update(
                event,
                Layout::new(&node),
                mouse::Cursor::Available(last_option),
                &renderer,
                &mut clipboard::Null,
                &mut shell,
            );
            if matches!(event, Event::Mouse(mouse::Event::ButtonPressed(_))) {
                assert!(shell.is_event_captured());
            }
            assert_eq!(messages, [30], "按下选项即提交一次，松开不重复提交");
        }
        frame(menu, &renderer, opened + duration);
        frame(menu, &renderer, opened + duration * 2);
    }
    assert!(view.overlay(&renderer).is_none());
    for (input, expected) in [(None, 20), (Some("3"), 30)] {
        for event in &click {
            view.update(&renderer, event.clone(), trigger);
        }
        let mut overlay = view.overlay(&renderer).expect("关闭后应能重新展开");
        let menu = overlay.as_overlay_mut();
        let node = menu.layout(&renderer, size);
        let mut messages = Vec::new();
        if let Some(input) = input {
            menu.update(
                &key_pressed(keyboard::Key::Character(input.into())),
                Layout::new(&node),
                mouse::Cursor::Unavailable,
                &renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut messages),
            );
            assert!(messages.is_empty());
        }
        // 上次临时定位到首项；重新展开后仍应确认原选中值，而不是旧焦点。
        menu.update(
            &key_pressed(keyboard::Key::Named(keyboard::key::Named::Enter)),
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &renderer,
            &mut clipboard::Null,
            &mut Shell::new(&mut messages),
        );
        assert_eq!(messages, [expected]);
    }
    assert!(view.overlay(&renderer).is_none());
}
