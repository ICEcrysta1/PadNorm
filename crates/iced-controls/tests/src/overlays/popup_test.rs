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
use iced::time::Instant;
use iced::window;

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
        popup_transition: crate::style::Transition {
            easing: crate::style::Easing::Linear,
            ..Style::default().popup_transition
        },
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
            |_| space().width(70).height(36),
        );
        let mut view = View::new(control, &renderer, viewport, Point::new(80.0, trigger_y));
        assert!(view.overlay(&renderer).is_none());
        let open = |view: &mut View<'_, ()>, renderer: &Renderer| {
            let cursor = view.node.bounds().center();
            for event in [
                mouse::Event::ButtonPressed(mouse::Button::Left),
                mouse::Event::ButtonReleased(mouse::Button::Left),
            ] {
                assert!(
                    view.update(renderer, Event::Mouse(event), cursor)
                        .0
                        .is_empty()
                );
            }
        };
        open(&mut view, &renderer);
        let start = Instant::now();
        let half = style.popup_transition.duration / 2;
        let frame = |view: &mut View<'_, ()>, renderer: &mut Renderer, step| {
            let mut overlay = view.overlay(renderer).expect("过渡结束前菜单应保留");
            let menu = overlay.as_overlay_mut();
            let node = menu.layout(renderer, viewport);
            menu.update(
                &Event::Window(window::Event::RedrawRequested(start + half * step)),
                Layout::new(&node),
                mouse::Cursor::Unavailable,
                renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut Vec::new()),
            );
            let node = menu.layout(renderer, viewport);
            renderer.reset(Rectangle::with_size(viewport));
            menu.draw(
                renderer,
                &Theme::Dark,
                &renderer::Style::default(),
                Layout::new(&node),
                mouse::Cursor::Unavailable,
            );
            let pixels = Headless::screenshot(renderer, Size::new(320, 240), 1.0, Color::BLACK);
            (node.bounds(), pixels)
        };
        let origin = frame(&mut view, &mut renderer, 0).0;
        let (middle, faded) = frame(&mut view, &mut renderer, 1);
        let (bounds, pixels) = frame(&mut view, &mut renderer, 2);
        assert_eq!(origin.y, if trigger_y < popup_y { 44.0 } else { 132.0 });
        assert_eq!(middle.y, (origin.y + popup_y) / 2.0);
        let center = middle.center_y() as usize * 320 + middle.center_x() as usize;
        assert!((1..255).contains(&faded[center * 4]));
        assert_eq!(
            bounds,
            Rectangle::new(Point::new(48.0, popup_y), Size::new(102.0, 68.0))
        );
        assert_eq!(
            pixels.as_chunks::<4>().0[(popup_y as usize + 1) * 320 + 49][0],
            corner_red
        );
        // 面板圆角不受 24px 高的触发器限制，半径为 32px 时该像素应在弧线外。
        assert_eq!(
            pixels.as_chunks::<4>().0[(popup_y as usize + 4) * 320 + 55][0],
            inset_red
        );
        {
            let mut overlay = view.overlay(&renderer).unwrap();
            let menu = overlay.as_overlay_mut();
            let node = menu.layout(&renderer, viewport);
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
        assert_eq!(frame(&mut view, &mut renderer, 3).0, bounds);
        let (closing, faded_out) = frame(&mut view, &mut renderer, 4);
        assert_eq!(closing, middle);
        assert_eq!(faded_out[center * 4], faded[center * 4]);
        if panel_radius == 10.0 {
            // 淡出途中再次点击触发器，从当前画面反向展开。
            open(&mut view, &renderer);
            assert_eq!(frame(&mut view, &mut renderer, 4).0, middle);
            assert_eq!(frame(&mut view, &mut renderer, 6).0, bounds);
            continue;
        }
        assert_eq!(frame(&mut view, &mut renderer, 5).0, origin);
        assert!(view.overlay(&renderer).is_none());
    }
}
