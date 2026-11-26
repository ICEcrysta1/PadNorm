//! 重复的面板、字段与提示布局；内容与业务含义由页面传入。

use std::borrow::Cow;

use iced::Border;
use iced::Color;
use iced::Element;
use iced::Fill;
use iced::Font;
use iced::Padding;
use iced::Pixels;
use iced::alignment;
use iced::font;
use iced::widget::Column;
use iced::widget::Container;
use iced::widget::Rule;
use iced::widget::Space;
use iced::widget::Text;
use iced::widget::column;
use iced::widget::container;
use iced::widget::row;
use iced::widget::rule;
use iced::widget::scrollable;
use iced::widget::text;

use super::super::theme;

pub(in crate::ui) const PROPERTY_PADDING: f32 = 20.0;

pub(in crate::ui) fn label<'a>(value: impl Into<Cow<'a, str>>) -> Text<'a> {
    text(value.into())
        .font(theme::FONT)
        .size(theme::TEXT_SIZE)
        .line_height(Pixels(theme::TEXT_LINE_HEIGHT))
        .color(theme::text_primary())
}

pub(in crate::ui) fn caption<'a>(value: impl Into<Cow<'a, str>>) -> Text<'a> {
    text(value.into())
        .font(theme::FONT)
        .size(theme::CAPTION_SIZE)
        .line_height(Pixels(theme::CAPTION_LINE_HEIGHT))
        .color(theme::text())
}

/// 三个区域共用的面板，页面继续设置自身的内边距和内容。
pub(in crate::ui) fn panel<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    background: Color,
) -> Container<'a, Message> {
    container(content)
        .width(Fill)
        .height(Fill)
        .style(move |_| container::Style {
            background: Some(background.into()),
            border: Border {
                color: theme::outline(),
                width: 1.0,
                radius: theme::PANEL_RADIUS.into(),
            },
            ..container::Style::default()
        })
}

/// 映射与插件右栏共用选中项卡片；图标直接等比展示，不添加底色和描边。
pub(in crate::ui) fn selection_summary<'a, Message: 'a>(
    icon: Element<'a, Message>,
    title: impl Into<Cow<'a, str>>,
    detail: Option<impl Into<Cow<'a, str>>>,
) -> Element<'a, Message> {
    let mut text = column![
        label(title)
            .font(Font {
                weight: font::Weight::Medium,
                ..theme::FONT
            })
            .color(theme::blue_text()),
    ]
    .spacing(4)
    .width(Fill);
    if let Some(detail) = detail {
        text = text.push(caption(detail));
    }
    container(
        row![icon, text]
            .spacing(8)
            .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding(8)
    .style(|_| container::Style {
        background: Some(theme::accent_background().into()),
        border: Border {
            radius: 6.0.into(),
            ..Border::default()
        },
        ..container::Style::default()
    })
    .into()
}

/// 滚动条轨道透明，滑块在所有交互状态下使用统一的主题颜色。
pub(in crate::ui) fn scrollable_style(
    iced_theme: &iced::Theme,
    status: scrollable::Status,
) -> scrollable::Style {
    let mut style = scrollable::default(iced_theme, status);
    style.vertical_rail.background = None;
    style.horizontal_rail.background = None;
    style.vertical_rail.scroller.background = theme::drag_handle().into();
    style.horizontal_rail.scroller.background = theme::drag_handle().into();
    style
}

pub(in crate::ui) const PANEL_SCROLL_INSET: f32 =
    theme::PANEL_RADIUS - theme::SCROLLBAR_WIDTH / 2.0;
const PANEL_SCROLL_SPACE: f32 = theme::SCROLLBAR_WIDTH + 2.0 * PANEL_SCROLL_INSET;

pub(in crate::ui) fn panel_scroll<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    padding: Padding,
) -> scrollable::Scrollable<'a, Message> {
    scroll_column(
        container(content)
            .width(Fill)
            .padding(padding.right(PANEL_SCROLL_SPACE)),
        scrollable::Scrollbar::default().margin(PANEL_SCROLL_INSET),
    )
    .height(Fill)
}

pub(super) fn scroll_column<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    scrollbar: scrollable::Scrollbar,
) -> scrollable::Scrollable<'a, Message> {
    scrollable(content)
        .style(scrollable_style)
        .direction(scrollable::Direction::Vertical(
            scrollbar
                .width(theme::SCROLLBAR_WIDTH)
                .scroller_width(theme::SCROLLBAR_WIDTH),
        ))
}

pub(in crate::ui) fn list_panel<'a, Message: 'a>(
    header: impl Into<Element<'a, Message>>,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    panel(
        column![
            container(header).padding([0, 20]),
            panel_scroll(
                content,
                Padding::ZERO.bottom(20.0 - PANEL_SCROLL_INSET).left(20.0)
            ),
        ]
        .spacing(16)
        .padding(Padding::ZERO.top(20.0).bottom(PANEL_SCROLL_INSET)),
        theme::background(),
    )
    .into()
}

/// 右栏内容随同留白滚动，页脚固定；沿用映射页的滚动条预留与20px内容边距。
pub(in crate::ui) fn property_panel<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    footer: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let editor = panel_scroll(
        content,
        Padding::ZERO
            .top(PROPERTY_PADDING - PANEL_SCROLL_INSET)
            .left(PROPERTY_PADDING),
    )
    .width(Fill);
    column![
        editor,
        container(footer)
            .padding(
                Padding::ZERO
                    .left(PROPERTY_PADDING)
                    .right(PANEL_SCROLL_SPACE)
            )
            .width(Fill)
    ]
    .spacing(14)
    .padding(Padding {
        top: PANEL_SCROLL_INSET,
        right: 0.0,
        bottom: PROPERTY_PADDING,
        left: 0.0,
    })
    .width(Fill)
    .height(Fill)
    .into()
}

/// 上方标签、下方控件，沿用属性面板的字段间距。
pub(in crate::ui) fn field<'a, Message: 'a>(
    title: &'a str,
    content: impl Into<Element<'a, Message>>,
) -> Column<'a, Message> {
    column![label(title).color(theme::text()), content.into(),]
        .spacing(10)
        .width(Fill)
}

#[expect(clippy::disallowed_methods, reason = "统一绘制列表分隔线")]
pub(in crate::ui) fn divider<'a>() -> Rule<'a> {
    rule::horizontal(1).style(|_| rule::Style {
        color: theme::control_hover(),
        radius: 0.0.into(),
        fill_mode: rule::FillMode::Full,
        snap: true,
    })
}

/// 属性面板反复出现的未保存提示，不自行推断页面是否已修改。
pub(in crate::ui) fn notice<'a, Message: 'a>(
    message: &'a str,
    detail: &'a str,
) -> Column<'a, Message> {
    let dot = container(Space::new().width(5).height(5)).style(|_| container::Style {
        background: Some(theme::warning().into()),
        border: Border {
            radius: 2.5.into(),
            ..Border::default()
        },
        ..container::Style::default()
    });
    column![
        row![dot, caption(message).color(theme::warning()),]
            .spacing(6)
            .align_y(alignment::Vertical::Center),
        caption(detail),
    ]
    .spacing(5)
}
