use std::time::Duration;

use iced::advanced::clipboard;
use iced::time::Instant;
use iced::window::RedrawRequest::NextFrame;
use iced::window::RedrawRequest::Wait;

use super::*;
use crate::style::Easing;
use crate::tests::headless_renderer;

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
                return (
                    node.size().height - style.dimensions.control_height,
                    shell.redraw_request(),
                );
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
