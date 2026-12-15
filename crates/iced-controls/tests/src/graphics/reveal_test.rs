use iced::Color;
use iced::advanced::Renderer as _;
use iced::advanced::clipboard;
use iced::advanced::renderer::Headless;
use iced::time::Duration;
use iced::time::Instant;
use iced::widget::stack;

use super::*;
use crate::style::Easing;
use crate::tests::headless_renderer;

#[test]
#[ignore = "需要 GPU 的配色扩散与软件渲染对照回归"]
fn reveal_keeps_the_initial_cursor_and_reaches_every_corner_at_high_dpi() {
    let runtime = iced::executor::Default::new().unwrap();
    let software = runtime
        .block_on(<Renderer as Headless>::new(
            iced::Font::DEFAULT,
            14.0.into(),
            Some("tiny-skia"),
        ))
        .unwrap();
    let size = Size::new(240, 150);
    let area = Rectangle::with_size(Size::new(160.0, 100.0));
    let transition = Transition {
        duration: Duration::from_millis(400),
        easing: Easing::Linear,
    };
    let old = window::Screenshot::new([32, 32, 32, 255].repeat(240 * 150), size, 1.5);
    for mut renderer in [headless_renderer(), software] {
        let mut view: Element<'_, ()> = stack![
            crate::layout::space().width(Fill).height(Fill),
            theme_reveal(&old, transition, ()),
        ]
        .into();
        let mut tree = Tree::new(&view);
        let node = view.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(area.size(), area.size()),
        );
        let start = Instant::now();
        for step in 0..=2 {
            let cursor = mouse::Cursor::Available(if step == 0 {
                Point::new(20.0, 20.0)
            } else {
                Point::new(150.0, 90.0)
            });
            let mut messages = Vec::new();
            view.as_widget_mut().update(
                &mut tree,
                &Event::Window(window::Event::RedrawRequested(
                    start + transition.duration / 2 * step,
                )),
                Layout::new(&node),
                cursor,
                &renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut messages),
                &area,
            );
            assert_eq!(messages.len(), usize::from(step == 2));
            renderer.reset(area);
            view.as_widget().draw(
                &tree,
                &mut renderer,
                &Theme::Dark,
                &renderer::Style::default(),
                Layout::new(&node),
                cursor,
                &area,
            );
            let pixels = Headless::screenshot(&mut renderer, size, 1.5, Color::WHITE);
            let pixel = |x: usize, y: usize| pixels.as_chunks::<4>().0[y * 240 + x][0];
            assert_eq!(pixel(30, 30), if step == 0 { 32 } else { 255 });
            assert_eq!(pixel(239, 149), if step == 2 { 255 } else { 32 });
            if step == 1 {
                assert_eq!(pixel(142, 30), 255);
                assert_eq!(pixel(160, 30), 32);
                assert_eq!(pixel(130, 130), 32);
            }
        }
        let binding = Arc::downgrade(&tree.children[1].state.downcast_ref::<State>().texture);
        let content: Element<'_, ()> =
            stack![crate::layout::space().width(Fill).height(Fill)].into();
        tree.diff(&content);
        assert!(binding.upgrade().is_none(), "扩散结束后应释放旧纹理");
        assert!(old.rgba.is_unique(), "渲染器不应保留上一主题的截图");
    }
}
