//! 文本绘制与横向裁剪。行高参与排版，字形上下边界由父视口限制。

use iced::Color;
use iced::Event;
use iced::Font;
use iced::Length;
use iced::Pixels;
use iced::Point;
use iced::Rectangle;
use iced::Renderer as NativeRenderer;
use iced::Size;
use iced::Theme;
use iced::Vector;
use iced::advanced::Clipboard;
use iced::advanced::Layout;
use iced::advanced::Shell;
use iced::advanced::Widget;
use iced::advanced::graphics;
use iced::advanced::layout;
use iced::advanced::overlay;
use iced::advanced::renderer;
use iced::advanced::text;
use iced::advanced::widget;
use iced::advanced::widget::Tree;
use iced::advanced::widget::tree;
use iced::mouse;

use super::Renderer;
use crate::Element;

/// 限制文字占用的宽度，保留超出行高的上下笔画，不改变布局和命中范围。
pub fn clip_horizontal<'a, Message: 'a>(
    content: impl Widget<Message, Theme, Renderer> + 'a,
) -> Element<'a, Message> {
    Element::new(HorizontalClip(content))
}

pub(crate) fn line_viewport(bounds: Rectangle, viewport: Rectangle) -> Option<Rectangle> {
    let visible = bounds.intersection(&viewport)?;
    Some(Rectangle {
        x: visible.x,
        width: visible.width,
        ..viewport
    })
}

// 复用原控件的状态树和布局，输入法、光标与选区仍使用原生坐标。
struct HorizontalClip<W>(W);

impl<Message, W: Widget<Message, Theme, Renderer>> Widget<Message, Theme, Renderer>
    for HorizontalClip<W>
{
    fn tag(&self) -> tree::Tag {
        self.0.tag()
    }

    fn state(&self) -> tree::State {
        self.0.state()
    }

    fn children(&self) -> Vec<Tree> {
        self.0.children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.0.diff(tree);
    }

    fn size(&self) -> Size<Length> {
        Widget::size(&self.0)
    }

    fn size_hint(&self) -> Size<Length> {
        self.0.size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.0.layout(tree, renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        self.0.operate(tree, layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        self.0.update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.0
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let Some(clip) = line_viewport(layout.bounds(), *viewport) else {
            return;
        };
        // 原生输入框会用行框再次裁剪段落，并在全选时单独创建裁剪层。
        let previous = renderer.text_viewport.replace(clip);
        self.0
            .draw(tree, renderer, theme, style, layout, cursor, &clip);
        renderer.text_viewport = previous;
    }

    fn overlay<'a>(
        &'a mut self,
        tree: &'a mut Tree,
        layout: Layout<'a>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'a, Message, Theme, Renderer>> {
        self.0
            .overlay(tree, layout, renderer, viewport, translation)
    }
}

impl Renderer {
    pub(super) fn text_clip(&self, bounds: Rectangle) -> Rectangle {
        match self.text_viewport {
            Some(viewport) => line_viewport(bounds, viewport).unwrap_or_default(),
            None => bounds,
        }
    }
}

impl text::Renderer for Renderer {
    type Font = Font;
    type Paragraph = <NativeRenderer as text::Renderer>::Paragraph;
    type Editor = <NativeRenderer as text::Renderer>::Editor;

    const ICON_FONT: Font = NativeRenderer::ICON_FONT;
    const CHECKMARK_ICON: char = NativeRenderer::CHECKMARK_ICON;
    const ARROW_DOWN_ICON: char = NativeRenderer::ARROW_DOWN_ICON;
    const SCROLL_UP_ICON: char = NativeRenderer::SCROLL_UP_ICON;
    const SCROLL_DOWN_ICON: char = NativeRenderer::SCROLL_DOWN_ICON;
    const SCROLL_LEFT_ICON: char = NativeRenderer::SCROLL_LEFT_ICON;
    const SCROLL_RIGHT_ICON: char = NativeRenderer::SCROLL_RIGHT_ICON;
    const ICED_LOGO: char = NativeRenderer::ICED_LOGO;

    fn default_font(&self) -> Font {
        self.inner.default_font()
    }

    fn default_size(&self) -> Pixels {
        self.inner.default_size()
    }

    fn fill_paragraph(
        &mut self,
        text: &Self::Paragraph,
        position: Point,
        color: Color,
        clip: Rectangle,
    ) {
        self.inner
            .fill_paragraph(text, position, color, self.text_clip(clip));
    }

    fn fill_editor(
        &mut self,
        editor: &Self::Editor,
        position: Point,
        color: Color,
        clip: Rectangle,
    ) {
        self.inner.fill_editor(editor, position, color, clip);
    }

    fn fill_text(&mut self, text: text::Text, position: Point, color: Color, clip: Rectangle) {
        self.inner
            .fill_text(text, position, color, self.text_clip(clip));
    }
}

impl graphics::text::Renderer for Renderer {
    fn fill_raw(&mut self, raw: graphics::text::Raw) {
        self.inner.fill_raw(raw);
    }
}
