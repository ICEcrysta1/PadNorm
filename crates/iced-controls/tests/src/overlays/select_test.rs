use std::cell::Cell;

use iced::Color;
use iced::Rectangle;
use iced::advanced::Layout;
use iced::advanced::Renderer as _;
use iced::advanced::Shell;
use iced::advanced::clipboard;
use iced::advanced::overlay;
use iced::advanced::renderer;
use iced::advanced::renderer::Headless;
use iced::keyboard;

use super::*;
use crate::graphics::embedded_svg;
use crate::style::Dimensions;
use crate::tests::View;
use crate::tests::headless_renderer;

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
            select_icon_size: 19,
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
#[ignore = "需要 GPU 的下拉选择事件回归"]
fn command_wheel_and_menu_click_send_values_to_the_caller() {
    let mut renderer = headless_renderer();
    let size = Size::new(320.0, 240.0);
    let origin = Point::new(20.0, 20.0);
    let builds = Cell::new(0);
    let control = dropdown(
        Style {
            background: Color::WHITE,
            control_outline: Color::WHITE,
            drag_handle: Color::BLACK,
            select_trigger_radius: 12.0.into(),
            scrollbar_radius: 0.0.into(),
            ..Style::default()
        },
        &[10_u8, 20, 30],
        Some(20),
        Some(std::convert::identity),
        button::raw(space().width(100).height(30)).padding(Padding::ZERO),
        |_, _| {
            builds.set(builds.get() + 1);
            button::raw(space().height(20))
                .width(Fill)
                .padding(Padding::ZERO)
                .style(|_, _| button::Style {
                    background: Some(Color::WHITE.into()),
                    ..button::Style::default()
                })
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
    for event in &click {
        assert!(view.update(&renderer, event.clone(), trigger).0.is_empty());
    }
    {
        let mut overlay = view.overlay(&renderer).expect("点击触发器应打开下拉");
        let menu = overlay.as_overlay_mut();
        // 给菜单留 55px，三条 20px 的选项会触发滚动条。
        let node = menu.layout(&renderer, Size::new(size.width, 105.0));
        assert_eq!(builds.get(), 3);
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
        let pixels = snapshot(menu, &mut renderer);
        assert_eq!(pixel(&pixels, 2, 2), 0);
        assert_eq!(pixel(&pixels, 8, 6), 255);
        let right = corner.width as usize;
        let inner_edge = right - 1;
        let thumb_end = inner_edge - 4;
        let thumb_start = thumb_end - 4;
        assert_eq!(pixel(&pixels, thumb_start + 2, 4), 255);
        assert_eq!(pixel(&pixels, thumb_start + 2, 5), 0);
        assert_eq!(pixel(&pixels, thumb_start - 1, 14), 255);
        assert_eq!(pixel(&pixels, thumb_start, 14), 0);
        assert_eq!(pixel(&pixels, thumb_end - 1, 14), 0);
        assert_eq!(pixel(&pixels, thumb_end, 14), 255);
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
        assert_eq!(pixel(&pixels, thumb_start + 2, bottom - 1), 0);
        assert_eq!(pixel(&pixels, thumb_start + 2, bottom), 255);

        let last_option = Point::new(row.center().x, viewport.y + viewport.height - 8.0);
        for event in &click {
            menu.update(
                event,
                Layout::new(&node),
                mouse::Cursor::Available(last_option),
                &renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut messages),
            );
        }
        assert_eq!(messages, [30]);
    }
    assert!(view.overlay(&renderer).is_none());
}
