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
use crate::Element;
use crate::style::Style;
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
    let Some(action) = action else {
        return button::list_entry(palette, selected, content).padding(padding);
    };
    let gap = palette.dimensions.compact_spacing;
    let row = row![container(content).width(Fill).clip(true), action]
        .spacing(gap)
        .align_y(Center);
    button::list_entry(palette, selected, row).padding(Padding::new(gap).left(padding.left))
}

pub(super) fn style(palette: Style, selected: bool, status: button::Status) -> button::Style {
    let active = selected || button::highlighted(status);
    button::Style {
        background: active.then_some(palette.control.into()),
        text_color: if active {
            palette.text_bright
        } else {
            palette.secondary
        },
        border: Border::default().rounded(palette.radius),
        ..button::Style::default()
    }
}
