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
use crate::graphics::Graphic;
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

/// 图标行的内容样式独立于按钮的悬浮、选中和点击状态。
pub enum IconEntryKind<'a, Message> {
    Normal,
    Muted,
    WithAction(Element<'a, Message>),
}

pub fn icon_entry<'a, Message: 'a>(
    palette: impl Into<Style>,
    selected: bool,
    icon: Graphic,
    name: impl Into<Cow<'a, str>>,
    hint: Text<'a>,
    kind: IconEntryKind<'a, Message>,
) -> button::Button<'a, Message> {
    let mut palette = palette.into();
    let dim = palette.dimensions;
    let (hint, action, right) = match kind {
        IconEntryKind::WithAction(action) => (hint, Some(action), dim.compact_spacing),
        IconEntryKind::Muted if !selected => {
            // 只压低图标和两行文字的透明度，整行底色始终由交互状态决定。
            let opacity = 0.5;
            palette.foreground = palette.foreground.scale_alpha(opacity);
            let hint = hint.color(palette.foreground_secondary.scale_alpha(opacity));
            (hint, None, dim.list_padding)
        }
        IconEntryKind::Normal | IconEntryKind::Muted => (hint, None, dim.list_padding),
    };
    let title = label(palette, name)
        .color_maybe(None::<Color>)
        .wrapping(Wrapping::None);
    let info = column![title, hint.wrapping(Wrapping::None)].spacing(dim.content_spacing);
    let content = row![
        icon.opacity(palette.foreground.a),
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
