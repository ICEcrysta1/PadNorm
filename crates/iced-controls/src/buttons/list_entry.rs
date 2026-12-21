//! 设备和插件列表使用整行底色标明选中项。

use std::borrow::Cow;

use iced::Center;
use iced::Fill;
use iced::widget::column;
use iced::widget::container;
use iced::widget::row;

use super::button;
use super::navigation;
use crate::Element;
use crate::style::Style;
use crate::text::Text;
use crate::text::label;
use crate::text::text::Wrapping;

pub fn list_entry<'a, Message: 'a>(
    palette: impl Into<Style>,
    selected: bool,
    content: impl Into<Element<'a, Message>>,
) -> button::Button<'a, Message> {
    let palette = palette.into();
    let entry = button::raw(content)
        .width(Fill)
        .padding(palette.dimensions.button_padding)
        .style(move |_, status| navigation::style(palette, false, status));
    entry.selected.set(selected);
    entry
}

pub fn icon_entry<'a, Message: 'a>(
    palette: impl Into<Style>,
    selected: bool,
    icon: impl Into<Element<'a, Message>>,
    name: impl Into<Cow<'a, str>>,
    hint: Text<'a>,
    action: Option<Element<'a, Message>>,
) -> button::Button<'a, Message> {
    let palette = palette.into();
    let dim = palette.dimensions;
    let right = if action.is_some() {
        dim.compact_spacing
    } else {
        dim.list_padding
    };
    let info =
        column![title(palette, name), hint.wrapping(Wrapping::None)].spacing(dim.content_spacing);
    let content = row![
        icon.into(),
        container(info).width(Fill).center_y(40).clip(true),
        action
    ]
    .spacing(dim.content_spacing)
    .align_y(Center);
    list_entry(palette, selected, content).padding(dim.button_padding.right(right))
}

pub fn switch_entry<'a, Message: 'a>(
    palette: impl Into<Style>,
    selected: bool,
    name: impl Into<Cow<'a, str>>,
    info: Option<Element<'a, Message>>,
    switch: Option<Element<'a, Message>>,
) -> button::Button<'a, Message> {
    let palette = palette.into();
    let dim = palette.dimensions;
    let heading = row![
        container(title(palette, name).width(Fill))
            .width(Fill)
            .center_y(Fill)
            .clip(true),
        switch,
    ]
    .height(dim.toggle_track_size.height)
    .align_y(Center);
    list_entry(
        palette,
        selected,
        column![heading, info].spacing(dim.content_spacing),
    )
}

fn title<'a>(palette: Style, name: impl Into<Cow<'a, str>>) -> Text<'a> {
    label(palette, name)
        .color(palette.text_bright)
        .wrapping(Wrapping::None)
}
