use iced::Rectangle;
use iced::Size;
use iced::Theme;
use iced::advanced::Layout;
use iced::advanced::Renderer as _;
use iced::advanced::layout::Limits;
use iced::advanced::renderer;
use iced::advanced::renderer::Headless;
use iced::advanced::widget::Tree;
use iced::mouse;

use super::*;
use crate::tests::headless_renderer;

#[test]
#[ignore = "需要 GPU 验证 Markdown 内嵌控件换肤后的实际颜色"]
fn cached_blocks_follow_palette_changes() {
    let mut renderer = headless_renderer();
    let viewport = Rectangle::with_size(Size::new(160.0, 160.0));
    let mut check = |source: &str, field: fn(&mut Style) -> &mut Color| {
        let items = parse(source);
        let mut tree = Tree::empty();
        let mut palette = Style::default();
        let mut frame = |color| {
            *field(&mut palette) = color;
            let mut content = view(palette, &items);
            tree.diff(&content);
            let node = content.as_widget_mut().layout(
                &mut tree,
                &renderer,
                &Limits::new(Size::ZERO, viewport.size()),
            );
            renderer.reset(viewport);
            content.as_widget().draw(
                &tree,
                &mut renderer,
                &Theme::Dark,
                &renderer::Style::default(),
                Layout::new(&node),
                mouse::Cursor::Unavailable,
                &viewport,
            );
            renderer.screenshot(Size::new(160, 160), 1.0, Color::BLACK)
        };
        // 只替换一个字段，检查对应像素确实变亮，允许细字形的抗锯齿混色。
        let dark = frame(Color::BLACK);
        let light = frame(Color::WHITE);
        assert!(
            dark.as_chunks::<4>()
                .0
                .iter()
                .zip(light.as_chunks::<4>().0)
                .any(|(a, b)| a[0] < 64 && b[0] > 192),
            "{source} 未跟随主题换色"
        );
    };
    let table = "| Column one | Column two | Column three |\n|---|---|---|\n| a | b | c |";
    let code = "```\nabcdefghijklmnopqrstuvwxyz0123456789\n```";
    check("# Heading", |p| &mut p.foreground);
    check("**Body**", |p| &mut p.foreground);
    check("1. Item", |p| &mut p.foreground_secondary);
    check("[**Link**](target)", |p| &mut p.accent);
    check(table, |p| &mut p.outline);
    check(table, |p| &mut p.outline_secondary);
    check(code, |p| &mut p.outline);
    check(code, |p| &mut p.control);
    check(code, |p| &mut p.foreground);
    check("`inline`", |p| &mut p.control);
    check("`inline`", |p| &mut p.foreground);
    check("![alt](image)", |p| &mut p.control);
    check("![alt](image)", |p| &mut p.foreground);
    check("> quote", |p| &mut p.outline_secondary);
    check("---", |p| &mut p.outline_secondary);
    check("- [x] done", |p| &mut p.accent);
    check("- [x] done", |p| &mut p.active_thumb);
    check("- [ ] todo", |p| &mut p.control);
}
