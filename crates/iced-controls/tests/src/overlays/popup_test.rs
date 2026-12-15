use iced::Color;
use iced::Event;
use iced::Padding;
use iced::Rectangle;
use iced::advanced::Layout;
use iced::advanced::Renderer as _;
use iced::advanced::Shell;
use iced::advanced::clipboard;
use iced::advanced::renderer;
use iced::advanced::renderer::Headless;
use iced::mouse;

use super::*;
use crate::layout::space;
use crate::style::Dimensions;
use crate::tests::View;
use crate::tests::headless_renderer;

#[test]
#[ignore = "需要 GPU 的弹层定位和关闭回归"]
fn popup_uses_panel_radius_and_configured_padding_and_gap() {
    let mut renderer = headless_renderer();
    let style = Style {
        panel: Color::WHITE,
        outline: Color::WHITE,
        dimensions: Dimensions {
            popup_padding: 16.0,
            popup_gap: 11.0,
            ..Dimensions::default()
        },
        ..Style::default()
    };
    let viewport = Size::new(320.0, 240.0);
    for (trigger_y, popup_y, panel_radius, corner_red, inset_red) in [
        (20.0, 55.0, 0.0, 255, 255),
        (20.0, 55.0, 10.0, 0, 255),
        (200.0, 121.0, 32.0, 0, 0),
    ] {
        let style = Style {
            panel_radius: panel_radius.into(),
            ..style
        };
        let control: Element<'_, ()> = panel(
            style,
            space().width(60).height(24),
            Padding::ZERO,
            true,
            space().width(70).height(36),
        );
        let mut view = View::new(control, &renderer, viewport, Point::new(80.0, trigger_y));
        assert!(view.overlay(&renderer).is_none());
        let cursor = view.node.bounds().center();
        for event in [
            mouse::Event::ButtonPressed(mouse::Button::Left),
            mouse::Event::ButtonReleased(mouse::Button::Left),
        ] {
            assert!(
                view.update(&renderer, Event::Mouse(event), cursor)
                    .0
                    .is_empty()
            );
        }
        {
            let mut overlay = view.overlay(&renderer).expect("点击触发器应打开菜单");
            let menu = overlay.as_overlay_mut();
            let node = menu.layout(&renderer, viewport);
            assert_eq!(
                node.bounds(),
                Rectangle::new(Point::new(48.0, popup_y), Size::new(102.0, 68.0))
            );
            renderer.reset(Rectangle::with_size(viewport));
            menu.draw(
                &mut renderer,
                &Theme::Dark,
                &renderer::Style::default(),
                Layout::new(&node),
                mouse::Cursor::Unavailable,
            );
            let pixels =
                Headless::screenshot(&mut renderer, Size::new(320, 240), 1.0, Color::BLACK);
            assert_eq!(
                pixels.as_chunks::<4>().0[(popup_y as usize + 1) * 320 + 49][0],
                corner_red
            );
            // 面板圆角不受 24px 高的触发器限制，半径为 32px 时该像素应在弧线外。
            assert_eq!(
                pixels.as_chunks::<4>().0[(popup_y as usize + 4) * 320 + 55][0],
                inset_red
            );
            let mut messages = Vec::new();
            let mut shell = Shell::new(&mut messages);
            menu.update(
                &Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                Layout::new(&node),
                mouse::Cursor::Available(Point::new(300.0, 10.0)),
                &renderer,
                &mut clipboard::Null,
                &mut shell,
            );
            assert!(shell.is_event_captured());
            assert!(shell.is_layout_invalid());
            assert!(messages.is_empty());
        }
        assert!(view.overlay(&renderer).is_none());
    }
}
