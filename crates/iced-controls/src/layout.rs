//! 布局组件、面板、滚动区、字段与提示行。

use std::borrow::Cow;

use iced::Border;
pub use iced::Center;
use iced::Color;
pub use iced::ContentFit;
use iced::Element;
pub use iced::Fill;
use iced::Font;
pub use iced::Length;
pub use iced::Padding;
pub use iced::Pixels;
pub use iced::Point;
pub use iced::Rectangle;
pub use iced::Right;
pub use iced::Shrink;
pub use iced::Size;
pub use iced::Transformation;
pub use iced::Vector;
pub use iced::alignment;
use iced::font;
pub use iced::widget::Column;
pub use iced::widget::Container;
pub use iced::widget::Row;
pub use iced::widget::Rule;
pub use iced::widget::column;
pub use iced::widget::container;
pub use iced::widget::pane_grid;
pub use iced::widget::pin;
pub use iced::widget::responsive;
pub use iced::widget::row;
pub use iced::widget::rule;
pub use iced::widget::scrollable;
pub use iced::widget::stack;

use crate::style::Style;
use crate::text::caption;
use crate::text::label;

pub const PROPERTY_PADDING: f32 = 20.0;

/// 三个区域共用的面板，页面继续设置自身的内边距和内容。
pub fn panel<'a, Message: 'a>(
    palette: impl Into<Style>,
    content: impl Into<Element<'a, Message>>,
    background: Color,
) -> Container<'a, Message> {
    let palette = palette.into();
    container(content)
        .width(Fill)
        .height(Fill)
        .style(move |_| container::Style {
            background: Some(background.into()),
            border: Border {
                color: palette.outline,
                width: 1.0,
                radius: palette.panel_radius,
            },
            ..container::Style::default()
        })
}

/// 映射与插件右栏共用选中项卡片；图标直接等比展示，不添加底色和描边。
pub fn selection_summary<'a, Message: 'a>(
    palette: impl Into<Style>,
    icon: Element<'a, Message>,
    title: impl Into<Cow<'a, str>>,
    detail: Option<impl Into<Cow<'a, str>>>,
) -> Element<'a, Message> {
    let palette = palette.into();
    let mut text = column![
        label(palette, title)
            .font(Font {
                weight: font::Weight::Medium,
                ..palette.font
            })
            .color(palette.blue_text),
    ]
    .spacing(4)
    .width(Fill);
    if let Some(detail) = detail {
        text = text.push(caption(palette, detail));
    }
    container(
        row![icon, text]
            .spacing(8)
            .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding(8)
    .style(move |_| container::Style {
        background: Some(palette.accent_background.into()),
        border: Border {
            radius: palette.summary_radius,
            ..Border::default()
        },
        ..container::Style::default()
    })
    .into()
}

/// 滚动条轨道透明，滑块在所有交互状态下使用统一的主题颜色。
fn scrollable_style(
    palette: impl Into<Style>,
    iced_theme: &iced::Theme,
    status: scrollable::Status,
) -> scrollable::Style {
    let palette = palette.into();
    let mut style = scrollable::default(iced_theme, status);
    style.vertical_rail.background = None;
    style.horizontal_rail.background = None;
    style.vertical_rail.scroller.background = palette.drag_handle.into();
    style.horizontal_rail.scroller.background = palette.drag_handle.into();
    style
}

pub const PANEL_SCROLL_INSET: f32 = 8.0;

pub fn panel_scroll<'a, Message: 'a>(
    palette: impl Into<Style>,
    content: impl Into<Element<'a, Message>>,
    padding: Padding,
) -> scrollable::Scrollable<'a, Message> {
    let palette = palette.into();
    scroll_column(
        palette,
        container(content)
            .width(Fill)
            .padding(padding.right(palette.scrollbar_width + 2.0 * palette.panel_scroll_inset)),
        scrollable::Scrollbar::default().margin(palette.panel_scroll_inset),
    )
    .height(Fill)
}

pub(super) fn scroll_column<'a, Message: 'a>(
    palette: Style,
    content: impl Into<Element<'a, Message>>,
    scrollbar: scrollable::Scrollbar,
) -> scrollable::Scrollable<'a, Message> {
    scrollable(content)
        .style(move |theme, status| scrollable_style(palette, theme, status))
        .direction(scrollable::Direction::Vertical(
            scrollbar
                .width(palette.scrollbar_width)
                .scroller_width(palette.scrollbar_width),
        ))
}

pub fn list_panel<'a, Message: 'a>(
    palette: impl Into<Style>,
    header: impl Into<Element<'a, Message>>,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let palette = palette.into();
    panel(
        palette,
        column![
            container(header).padding([0, 20]),
            panel_scroll(
                palette,
                content,
                Padding::ZERO
                    .bottom(20.0 - palette.panel_scroll_inset)
                    .left(20.0)
            ),
        ]
        .spacing(16)
        .padding(Padding::ZERO.top(20.0).bottom(palette.panel_scroll_inset)),
        palette.background,
    )
    .into()
}

/// 右栏内容随同留白滚动，页脚固定；沿用映射页的滚动条预留与20px内容边距。
pub fn property_panel<'a, Message: 'a>(
    palette: impl Into<Style>,
    content: impl Into<Element<'a, Message>>,
    footer: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let palette = palette.into();
    let editor = panel_scroll(
        palette,
        content,
        Padding::ZERO
            .top(PROPERTY_PADDING - palette.panel_scroll_inset)
            .left(PROPERTY_PADDING),
    )
    .width(Fill);
    column![
        editor,
        container(footer)
            .padding(
                Padding::ZERO
                    .left(PROPERTY_PADDING)
                    .right(palette.scrollbar_width + 2.0 * palette.panel_scroll_inset)
            )
            .width(Fill)
    ]
    .spacing(14)
    .padding(Padding {
        top: palette.panel_scroll_inset,
        right: 0.0,
        bottom: PROPERTY_PADDING,
        left: 0.0,
    })
    .width(Fill)
    .height(Fill)
    .into()
}

/// 上方标签、下方控件，沿用属性面板的字段间距。
pub fn field<'a, Message: 'a>(
    palette: impl Into<Style>,
    title: &'a str,
    content: impl Into<Element<'a, Message>>,
) -> Column<'a, Message> {
    let palette = palette.into();
    column![label(palette, title).color(palette.text), content.into(),]
        .spacing(10)
        .width(Fill)
}

#[expect(clippy::disallowed_methods, reason = "统一绘制列表分隔线")]
pub fn divider<'a>(palette: impl Into<Style>) -> Rule<'a> {
    let palette = palette.into();
    rule::horizontal(1).style(move |_| rule::Style {
        color: palette.control_hover,
        radius: 0.0.into(),
        fill_mode: rule::FillMode::Full,
        snap: true,
    })
}

/// 属性面板反复出现的未保存提示，不自行推断页面是否已修改。
pub fn notice<'a, Message: 'a>(
    palette: impl Into<Style>,
    message: &'a str,
    detail: &'a str,
) -> Column<'a, Message> {
    let palette = palette.into();
    let dot = container(space().width(5).height(5)).style(move |_| container::Style {
        background: Some(palette.warning.into()),
        border: Border {
            radius: palette.notice_radius,
            ..Border::default()
        },
        ..container::Style::default()
    });
    column![
        row![dot, caption(palette, message).color(palette.warning_text),]
            .spacing(6)
            .align_y(alignment::Vertical::Center),
        caption(palette, detail),
    ]
    .spacing(5)
}

/// 创建可按需设置宽高的留白。
pub fn space() -> iced::widget::Space {
    iced::widget::Space::new()
}
