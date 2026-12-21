//! 单行文本输入的构造、字体和状态外观。

use iced::Border;
use iced::Event;
use iced::Fill;
use iced::Length;
use iced::Rectangle;
use iced::Size;
use iced::Theme;
use iced::advanced::Clipboard;
use iced::advanced::Layout;
use iced::advanced::Shell;
use iced::advanced::Widget;
use iced::advanced::layout;
use iced::advanced::renderer;
use iced::advanced::widget;
use iced::advanced::widget::Tree;
use iced::advanced::widget::tree;
use iced::mouse;
use iced::widget::text;
pub use iced::widget::text_input::Status;
pub use iced::widget::text_input::Style;

use crate::Element;
use crate::render::Renderer;
use crate::style::Style as ControlStyle;

pub type TextInput<'a, Message> = iced::widget::TextInput<'a, Message, iced::Theme, Renderer>;

/// 创建使用原生文本编辑交互的单行输入。
#[expect(clippy::disallowed_methods, reason = "控件包的原生文本框入口")]
pub fn view<'a, Message: Clone + 'a>(
    palette: impl Into<ControlStyle>,
    placeholder: &str,
    value: &str,
    configure: impl FnOnce(TextInput<'a, Message>) -> TextInput<'a, Message>,
) -> Element<'a, Message> {
    let palette = palette.into();
    let input = TextInput::new(placeholder, value)
        .width(Fill)
        .padding(palette.dimensions.input_padding)
        .font(palette.font)
        .size(palette.text_size)
        .line_height(text::LineHeight::Absolute(palette.text_line_height.into()))
        .style(move |theme, status| style(palette, theme, status));
    Element::new(SingleLine(configure(input)))
}

// 直接复用原生编辑状态、排版和事件，避免改变光标、选区及输入法的位置。
struct SingleLine<'a, Message>(TextInput<'a, Message>);

impl<Message: Clone> Widget<Message, Theme, Renderer> for SingleLine<'_, Message> {
    fn tag(&self) -> tree::Tag {
        self.0.tag()
    }

    fn state(&self) -> tree::State {
        self.0.state()
    }

    fn diff(&self, tree: &mut Tree) {
        self.0.diff(tree);
    }

    fn size(&self) -> Size<Length> {
        Widget::size(&self.0)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.0.layout(tree, renderer, limits, None)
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
        _: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        renderer.with_single_line(*viewport, |renderer| {
            self.0
                .draw(tree, renderer, theme, layout, cursor, None, viewport);
        });
    }
}

pub fn style(palette: impl Into<ControlStyle>, _: &iced::Theme, status: Status) -> Style {
    let palette = palette.into();
    Style {
        background: palette.background.into(),
        border: Border {
            color: match status {
                Status::Focused { .. } => palette.blue,
                Status::Hovered => palette.outline,
                Status::Active | Status::Disabled => palette.control_outline,
            },
            width: palette.dimensions.outline_width,
            radius: palette.radius,
        },
        icon: palette.secondary,
        placeholder: palette.secondary,
        value: if matches!(status, Status::Disabled) {
            palette.secondary
        } else {
            palette.text_primary
        },
        selection: palette.accent_background,
    }
}

#[cfg(test)]
#[path = "../../tests/src/fields/input_test.rs"]
mod tests;
