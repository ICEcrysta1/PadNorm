//! 设备和插件列表使用整行底色标明选中项。

use std::borrow::Cow;

use iced::Center;
use iced::Color;
use iced::Fill;
use iced::widget::column;
use iced::widget::container;
use iced::widget::row;

use super::button;
use super::navigation;
use crate::Element;
use crate::style::Style;
use crate::text::Text;
use crate::text::clip_horizontal;
use crate::text::label;
use crate::text::text::Wrapping;

pub fn list_entry<'a, Message: 'a>(
    palette: impl Into<Style>,
    selected: bool,
    content: impl Into<Element<'a, Message>>,
) -> button::Button<'a, Message> {
    let palette = palette.into();
    entry(palette, selected, content, palette.foreground)
}

pub(super) fn entry<'a, Message: 'a>(
    palette: Style,
    selected: bool,
    content: impl Into<Element<'a, Message>>,
    idle_text: Color,
) -> button::Button<'a, Message> {
    button::raw(content)
        .width(Fill)
        .padding(palette.dimensions.button_padding)
        .selected(selected)
        .style(move |status| {
            let mut style = navigation::style(palette, status);
            if matches!(status, button::Status::Idle | button::Status::Disabled) {
                style.text_color = idle_text;
            }
            style
        })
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
    let title = label(palette, name)
        .color_maybe(None::<Color>)
        .wrapping(Wrapping::None);
    let info = column![title, hint.wrapping(Wrapping::None)].spacing(dim.content_spacing);
    let content = row![
        icon.into(),
        clip_horizontal(container(info).width(Fill).center_y(40)),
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
    // 设备名使用卡片自身的主前景色，开关只负责自己的交互反馈。
    let heading = row![
        clip_horizontal(
            container(label(palette, name).wrapping(Wrapping::None).width(Fill))
                .width(Fill)
                .center_y(Fill)
        ),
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
