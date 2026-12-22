//! 共用图文内容的操作按钮、菜单项和静态标记。

use std::borrow::Cow;

use iced::Border;
use iced::Center;
use iced::Fill;
use iced::Length;
use iced::widget::container;
use iced::widget::row;

use super::button;
use crate::Element;
use crate::graphics::operation_icon;
use crate::style::Style;
use crate::text::inherited_label;

fn content<'a, M: 'a>(
    palette: Style,
    icon: Option<&'static [u8]>,
    title: impl Into<Cow<'a, str>>,
) -> Element<'a, M> {
    row![
        icon.map(|data| operation_icon(data, palette.dimensions.icon_size, None)),
        inherited_label(palette, title),
    ]
    .spacing(palette.dimensions.content_spacing)
    .align_y(Center)
    .into()
}

pub fn action<'a, M: 'a>(
    palette: impl Into<Style>,
    icon: &'static [u8],
    title: impl Into<Cow<'a, str>>,
    tone: button::Tone,
    width: Length,
) -> button::Button<'a, M> {
    let palette = palette.into();
    let content = content(palette, Some(icon), title);
    button::view(palette, container(content).center_x(width), tone).width(width)
}

pub fn badge<'a, M: 'a>(
    palette: impl Into<Style>,
    icon: &'static [u8],
    title: impl Into<Cow<'a, str>>,
) -> Element<'a, M> {
    let palette = palette.into();
    container(content(palette, Some(icon), title))
        .padding(palette.dimensions.button_padding)
        .style(move |_| container::Style {
            text_color: Some(palette.foreground),
            background: Some(palette.control.into()),
            border: Border::default().rounded(palette.radius),
            ..container::Style::default()
        })
        .into()
}

#[derive(Clone, Copy)]
pub enum MenuTone {
    Normal,
    Selected,
    Danger,
}

pub fn menu_item<'a, M: 'a>(
    palette: impl Into<Style>,
    icon: Option<&'static [u8]>,
    title: impl Into<Cow<'a, str>>,
    tone: MenuTone,
) -> button::Button<'a, M> {
    let palette = palette.into();
    let content = content(palette, icon, title);
    button::raw(content)
        .width(Fill)
        .padding(palette.dimensions.popup_padding)
        .selected(matches!(tone, MenuTone::Selected))
        .style(move |status| {
            let mut style = button::navigation_style(palette, status);
            if matches!(tone, MenuTone::Danger) && status != button::Status::Disabled {
                style.text_color = palette.danger_text;
            }
            style
        })
}
