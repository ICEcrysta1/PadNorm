use std::cell::Cell;

use iced::Color;
use iced::Rectangle;
use iced::advanced::Layout;
use iced::advanced::Renderer as _;
use iced::advanced::Shell;
use iced::advanced::clipboard;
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
            select_trigger_radius: 12.0.into(),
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
        let node = menu.layout(&renderer, size);
        assert_eq!(builds.get(), 3);
        renderer.reset(Rectangle::with_size(size));
        menu.draw(
            &mut renderer,
            &Theme::Dark,
            &renderer::Style::default(),
            Layout::new(&node),
            mouse::Cursor::Unavailable,
        );
        let pixels = Headless::screenshot(&mut renderer, Size::new(320, 240), 1.0, Color::BLACK);
        let corner = node.bounds();
        let pixel = |x: usize, y: usize| {
            pixels.as_chunks::<4>().0[(corner.y as usize + y) * 320 + corner.x as usize + x][0]
        };
        assert_eq!(pixel(2, 2), 0);
        assert_eq!(pixel(8, 6), 255);
        let row = Layout::new(&node)
            .children()
            .next()
            .unwrap()
            .children()
            .next()
            .unwrap()
            .children()
            .next()
            .expect("下拉必须布局首项")
            .bounds()
            .center();
        let mut messages = Vec::new();
        for event in &click {
            menu.update(
                event,
                Layout::new(&node),
                mouse::Cursor::Available(row),
                &renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut messages),
            );
        }
        assert_eq!(messages, [10]);
    }
    assert!(view.overlay(&renderer).is_none());
}
