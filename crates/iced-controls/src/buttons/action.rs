//! 共用图文内容的操作按钮、菜单项和静态标记。

use std::borrow::Cow;

use iced::Border;
use iced::Center;
use iced::Color;
use iced::Fill;
use iced::Length;
use iced::widget::container;
use iced::widget::row;

use super::button;
use crate::Element;
use crate::graphics::operation_icon;
use crate::style::Style;
use crate::text::label;

fn content<'a, M: 'a>(
    palette: Style,
    icon: Option<&'static [u8]>,
    title: impl Into<Cow<'a, str>>,
    color: Option<Color>,
) -> Element<'a, M> {
    row![
        icon.map(|data| operation_icon(data, palette.dimensions.icon_size, color)),
        label(palette, title).color_maybe(color),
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
    let content = content(palette, Some(icon), title, None);
    button::view(palette, container(content).center_x(width), tone).width(width)
}

pub fn badge<'a, M: 'a>(
    palette: impl Into<Style>,
    icon: &'static [u8],
    title: impl Into<Cow<'a, str>>,
) -> Element<'a, M> {
    let palette = palette.into();
    container(content(
        palette,
        Some(icon),
        title,
        Some(palette.text_bright),
    ))
    .padding(palette.dimensions.button_padding)
    .style(move |_| container::Style {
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
    let content = content(palette, icon, title, None);
    button::raw(content)
        .width(Fill)
        .padding(palette.dimensions.popup_padding)
        .style(move |_, status| {
            let mut style = super::navigation::style(palette, false, status);
            if status != button::Status::Disabled {
                style.text_color = match tone {
                    MenuTone::Normal => palette.text_primary,
                    MenuTone::Selected => palette.blue_text,
                    MenuTone::Danger => palette.danger_text,
                };
            }
            style
        })
}
