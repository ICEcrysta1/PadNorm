//! 导航和折叠标题共用整行按钮，行尾操作参与同一棵控件树的布局与命中。

use std::borrow::Cow;

use iced::Border;
use iced::Center;
use iced::Color;
use iced::Fill;
use iced::Padding;
use iced::widget::container;
use iced::widget::row;
use iced::widget::text::Wrapping;

use super::button;
use super::list_entry;
use crate::Element;
use crate::style::Style;
use crate::text::clip_horizontal;
use crate::text::label;

pub fn navigation<'a, M: 'a>(
    palette: impl Into<Style>,
    selected: bool,
    icon: impl Into<Element<'a, M>>,
    title: impl Into<Cow<'a, str>>,
    action: Option<Element<'a, M>>,
) -> button::Button<'a, M> {
    let palette = palette.into();
    let dim = palette.dimensions;
    let title = label(palette, title)
        .color_maybe(None::<Color>)
        .wrapping(Wrapping::None);
    let content = row![icon.into(), title]
        .spacing(dim.content_spacing)
        .align_y(Center);
    row_button(palette, selected, content, action, dim.button_padding).height(dim.control_height)
}

pub(super) fn row_button<'a, M: 'a>(
    palette: Style,
    selected: bool,
    content: impl Into<Element<'a, M>>,
    action: Option<Element<'a, M>>,
    padding: Padding,
) -> button::Button<'a, M> {
    let (content, padding) = if let Some(action) = action {
        let gap = palette.dimensions.compact_spacing;
        let row = row![clip_horizontal(container(content).width(Fill)), action]
            .spacing(gap)
            .align_y(Center);
        (row.into(), Padding::new(gap).left(padding.left))
    } else {
        (content.into(), padding)
    };
    list_entry::entry(palette, selected, content, palette.foreground_secondary).padding(padding)
}

pub(crate) fn style(palette: Style, status: button::Status) -> button::Style {
    use button::Status;
    button::Style {
        background: match status {
            Status::Selected | Status::Child { selected: true } => Some(palette.control.into()),
            Status::Hovered | Status::Pressed | Status::Child { selected: false } => {
                Some(palette.control_hover.into())
            }
            Status::Idle | Status::Disabled => None,
        },
        text_color: if status.highlighted() {
            palette.foreground
        } else {
            palette.foreground_secondary
        },
        border: Border::default().rounded(palette.radius),
        ..button::Style::default()
    }
}
