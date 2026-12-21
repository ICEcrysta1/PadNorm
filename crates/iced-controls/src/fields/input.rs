//! 单行文本输入的构造、字体和状态外观。

use std::cell::Cell;
use std::rc::Rc;

use iced::Border;
use iced::Event;
use iced::Fill;
use iced::Length;
use iced::Padding;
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
use iced::widget::container;
use iced::widget::stack;
use iced::widget::text;
pub use iced::widget::text_input::Status;
pub use iced::widget::text_input::Style;

use crate::Element;
use crate::graphics::operation_icon;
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

/// 搜索图标沿用同一帧输入框的前景色，点击图标仍由原生输入框处理。
pub fn search<'a, Message: Clone + 'a>(
    palette: impl Into<ControlStyle>,
    placeholder: &str,
    value: &str,
    icon: &'static [u8],
    on_input: impl Fn(String) -> Message + 'a,
    action: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let palette = palette.into();
    let padding = palette.dimensions.input_padding;
    let spacing = palette.dimensions.compact_spacing;
    let icon_size = palette.dimensions.icon_size;
    let left = padding.left * 2.0 + icon_size as f32;
    let right = if action.is_some() {
        // 右侧图标的按钮内距和外侧留白各占一圈。
        icon_size as f32 + 4.0 * spacing
    } else {
        spacing
    };
    let color = Rc::new(Cell::new(palette.foreground_secondary));
    let tint = Rc::clone(&color);
    let input = view(palette, placeholder, value, |input| {
        input
            .on_input(on_input)
            .padding(padding.left(left).right(right))
            .style(move |theme, status| {
                let style = style(palette, theme, status);
                tint.set(style.icon);
                style
            })
    });
    let icon = container(operation_icon(icon, icon_size, None))
        .padding(Padding::ZERO.left(padding.left))
        .center_y(Fill)
        .style(move |_| container::Style::default().color(color.get()));
    let action = action.map(|action| container(action).padding(spacing).align_right(Fill));
    // 图标层只覆盖输入框，避免 Iced 合并图层时沿用侧栏滚动区的裁剪范围。
    stack![input, icon, action].clip(true).into()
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
    let (color, outline) = match status {
        Status::Focused { .. } => (palette.foreground, palette.outline),
        Status::Hovered => (palette.foreground, palette.outline_secondary),
        Status::Active | Status::Disabled => {
            (palette.foreground_secondary, palette.outline_secondary)
        }
    };
    Style {
        background: palette.background.into(),
        border: Border {
            color: outline,
            width: palette.dimensions.outline_width,
            radius: palette.radius,
        },
        icon: color,
        placeholder: color,
        value: color,
        selection: palette.accent.scale_alpha(0.35),
    }
}

#[cfg(test)]
#[path = "../../tests/src/fields/input_test.rs"]
mod tests;
