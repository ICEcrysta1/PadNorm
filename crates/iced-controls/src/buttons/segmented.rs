//! 横向分段按钮和纵向导航，直接按调用方的选中状态绘制。

use std::fmt::Display;

use iced::Border;
use iced::Color;
use iced::Event;
use iced::Fill;
use iced::Length;
use iced::Padding;
use iced::Pixels;
use iced::Rectangle;
use iced::Size;
use iced::Theme;
use iced::Vector;
use iced::advanced::Clipboard;
use iced::advanced::Layout;
use iced::advanced::Shell;
use iced::advanced::Widget;
use iced::advanced::layout;
use iced::advanced::renderer;
use iced::advanced::widget;
use iced::advanced::widget::Tree;
use iced::mouse;
use iced::widget::Row;
use iced::widget::container;
use iced::widget::text;

use crate::Element;
use crate::button;
use crate::layout::Column;
use crate::layout::Container;
use crate::render::Renderer;
use crate::style::Radius;
use crate::style::Style;

#[derive(Debug, Clone, Copy)]
pub enum Appearance {
    Inset,
    Tabs,
}

/// 任意数量的选项共享布局；点击已选项仍发送消息，选中结果由调用方决定。
pub fn view<'a, T, Message>(
    palette: impl Into<Style>,
    options: &[T],
    is_selected: impl Fn(T) -> bool,
    on_press: impl Fn(T) -> Option<Message>,
    appearance: Appearance,
) -> Container<'a, Message>
where
    T: Copy + Display + 'a,
    Message: Clone + 'a,
{
    let palette = palette.into();
    let dimensions = palette.dimensions;
    let padding = dimensions.segmented_padding;
    let height = (dimensions.control_height - 2.0 * padding).max(0.0);
    let (width, inset) = match appearance {
        Appearance::Inset => (Length::Fill, Padding::ZERO),
        Appearance::Tabs => (Length::Shrink, dimensions.tab_padding),
    };

    let buttons = options.iter().copied().map(|option| {
        button::raw(
            container(
                text(option.to_string())
                    .font(palette.font)
                    .size(palette.text_size)
                    .wrapping(text::Wrapping::None)
                    .line_height(Pixels(palette.text_line_height)),
            )
            .center_x(width)
            .center_y(Fill)
            .clip(true),
        )
        .width(width)
        .height(height)
        .padding(Padding::ZERO.top(inset.top).bottom(inset.bottom))
        .on_press_maybe(on_press(option))
        .style(item_style(
            palette,
            is_selected(option),
            palette.segment_radius,
            palette.text,
        ))
        .into()
    });
    let row = Row::with_children(buttons)
        .spacing(dimensions.segmented_spacing)
        .width(width);
    let content = match appearance {
        Appearance::Inset => row.into(),
        Appearance::Tabs => Element::new(Tabs {
            row,
            padding: inset,
        }),
    };
    container(content)
        .width(width)
        .padding(padding)
        .style(move |_| container::Style {
            background: Some(palette.background.into()),
            border: Border::default().rounded(palette.radius),
            ..container::Style::default()
        })
}

/// 调用方提供各导航项的选中状态、内容和消息。
pub fn navigation<'a, Message: Clone + 'a>(
    palette: impl Into<Style>,
    items: impl IntoIterator<Item = (bool, Element<'a, Message>, Message)>,
    padding: impl Into<Padding>,
    spacing: f32,
) -> Element<'a, Message> {
    let palette = palette.into();
    let padding = padding.into();
    let buttons = items.into_iter().map(|(selected, content, message)| {
        button::raw(content)
            .width(Fill)
            .height(palette.dimensions.control_height)
            .padding(padding)
            .on_press(message)
            .style(item_style(
                palette,
                selected,
                palette.radius,
                palette.text_bright,
            ))
            .into()
    });
    Column::with_children(buttons).spacing(spacing).into()
}

fn item_style(
    palette: Style,
    selected: bool,
    radius: Radius,
    hover_text: Color,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: if selected {
                Some(palette.control_hover.into())
            } else {
                hovered.then_some(palette.control.into())
            },
            text_color: match status {
                button::Status::Disabled => palette.text.scale_alpha(0.45),
                _ if selected => palette.text_bright,
                _ if hovered => hover_text,
                _ => palette.text,
            },
            border: Border::default().rounded(radius),
            ..button::Style::default()
        }
    }
}

/// 页签先为文字留足空间，再按可用宽度均分横向内距。
struct Tabs<'a, Message> {
    row: Row<'a, Message, Theme, Renderer>,
    padding: Padding,
}

impl<Message> Widget<Message, Theme, Renderer> for Tabs<'_, Message> {
    fn children(&self) -> Vec<Tree> {
        self.row.children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.row.diff(tree);
    }

    fn size(&self) -> Size<Length> {
        self.row.size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let row = self.row.layout(tree, renderer, limits);
        let count = row.children().len() as f32;
        let padding = self.padding.left + self.padding.right;
        let free = limits.max().width - row.size().width;
        if padding == 0.0 || free <= 0.0 || count == 0.0 {
            return row;
        }
        // 保留调用方指定的左右比例，命中和绘制共用扩展后的边界。
        let extra = padding.min(free / count);
        let offset = Vector::new(extra * self.padding.left / padding, 0.0);
        let children = row
            .children()
            .iter()
            .enumerate()
            .map(|(index, button)| {
                let bounds = button.bounds();
                let content = button
                    .children()
                    .iter()
                    .cloned()
                    .map(|node| node.translate(offset))
                    .collect();
                layout::Node::with_children(Size::new(bounds.width + extra, bounds.height), content)
                    .move_to((bounds.x + index as f32 * extra, bounds.y))
            })
            .collect();
        layout::Node::with_children(
            Size::new(row.size().width + extra * count, row.size().height),
            children,
        )
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        self.row.operate(tree, layout, renderer, operation);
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
        self.row.update(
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
        self.row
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
        self.row
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
    }
}
