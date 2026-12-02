use iced::Event;
use iced::Padding;
use iced::Rectangle;
use iced::advanced::Layout;
use iced::advanced::Shell;
use iced::advanced::clipboard;
use iced::mouse;

use super::*;
use crate::button;
use crate::layout::space;
use crate::style::Dimensions;
use crate::tests::View;
use crate::tests::headless_renderer;

#[test]
#[ignore = "需要 GPU 的弹层定位和关闭回归"]
fn popup_uses_configured_padding_and_gap_above_and_below_its_trigger() {
    let renderer = headless_renderer();
    let style = Style {
        dimensions: Dimensions {
            popup_padding: 16.0,
            popup_gap: 11.0,
            ..Dimensions::default()
        },
        ..Style::default()
    };
    let viewport = Size::new(320.0, 240.0);
    for (trigger_y, popup_y) in [(20.0, 55.0), (200.0, 121.0)] {
        let trigger = button::raw(space().width(60).height(24))
            .padding(Padding::ZERO)
            .on_press(());
        let control: Element<'_, ()> = panel(style, trigger, space().width(70).height(36));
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
