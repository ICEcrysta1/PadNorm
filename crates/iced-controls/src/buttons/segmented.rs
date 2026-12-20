//! 横向分段按钮和纵向导航，直接按调用方的选中状态绘制。

use iced::Border;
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
use crate::style::Style;

/// 选项按文字宽度排列，选中状态和点击消息由调用方提供。
pub fn view<'a, Message: Clone + 'a>(
    palette: impl Into<Style>,
    items: impl IntoIterator<Item = (bool, String, Message)>,
) -> Container<'a, Message> {
    let palette = palette.into();
    let dimensions = palette.dimensions;
    let padding = dimensions.tab_padding;
    let buttons = items.into_iter().map(|(selected, label, message)| {
        button::raw(
            container(
                text(label)
                    .font(palette.font)
                    .size(palette.text_size)
                    .wrapping(text::Wrapping::None)
                    .line_height(Pixels(palette.text_line_height)),
            )
            .clip(true),
        )
        .padding(Padding::ZERO.top(padding.top).bottom(padding.bottom))
        .on_press(message)
        .style(item_style(
            palette,
            selected,
            Border {
                radius: palette.segment_radius,
                width: dimensions.outline_width,
                color: palette.control_outline,
            },
        ))
        .into()
    });
    let row = Row::with_children(buttons)
        .spacing(dimensions.segmented_spacing)
        .width(Length::Shrink);
    container(Element::new(Tabs { row, padding })).center_y(dimensions.control_height)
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
                Border::default().rounded(palette.radius),
            ))
            .into()
    });
    Column::with_children(buttons).spacing(spacing).into()
}

fn item_style(
    palette: Style,
    selected: bool,
    border: Border,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let highlighted = selected || status == button::Status::Hovered;
        button::Style {
            background: highlighted.then_some(palette.control.into()),
            text_color: if highlighted {
                palette.text_bright
            } else {
                palette.secondary
            },
            border: if highlighted {
                border.width(0.0)
            } else {
                border
            },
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
