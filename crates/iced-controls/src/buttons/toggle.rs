//! 受控开关的轨道、滑块、状态外观与点击交互。

use iced::Border;
use iced::Element;
use iced::Fill;
use iced::Padding;
use iced::Size;
use iced::Theme;
use iced::widget::container;
use iced::widget::row;

use crate::button;
use crate::layout::space;
use crate::style::Style;

/// 值由调用方维护；没有消息时轨道和滑块同时进入禁用样式。
pub fn view<'a, Message: Clone + 'a>(
    palette: impl Into<Style>,
    value: bool,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    let palette = palette.into();
    let enabled = on_press.is_some();
    let opacity = if enabled { 1.0 } else { 0.45 };
    // 用按钮组合使轨道与滑块可以独立设置宽高。
    let thumb = move |_: &iced::Theme| container::Style {
        background: Some(
            if value && enabled {
                palette.active_thumb
            } else {
                palette.text
            }
            .scale_alpha(opacity)
            .into(),
        ),
        border: Border {
            radius: palette.toggle_thumb_radius,
            ..Border::default()
        },
        ..container::Style::default()
    };
    with_style(
        value,
        on_press,
        ToggleLayout {
            track: palette.dimensions.toggle_track_size,
            thumb: palette.dimensions.toggle_thumb_size,
            padding: palette.dimensions.toggle_padding,
        },
        move |_, status| {
            let background = if value {
                palette.accent_emphasis
            } else {
                palette.control_outline
            };
            button::Style {
                background: Some(
                    match status {
                        button::Status::Disabled => palette.control_hover.scale_alpha(opacity),
                        button::Status::Hovered => {
                            if value {
                                palette.blue
                            } else {
                                palette.outline
                            }
                        }
                        button::Status::Active | button::Status::Pressed => background,
                    }
                    .into(),
                ),
                border: Border {
                    radius: palette.toggle_track_radius,
                    ..Border::default()
                },
                ..button::Style::default()
            }
        },
        thumb,
    )
}

pub struct ToggleLayout {
    pub track: Size,
    pub thumb: Size,
    pub padding: Padding,
}

/// 调用方维护开关值。没有点击消息时，原生按钮进入禁用状态。
pub fn with_style<'a, Message: Clone + 'a>(
    value: bool,
    on_press: Option<Message>,
    layout: ToggleLayout,
    track: impl Fn(&Theme, button::Status) -> button::Style + 'a,
    thumb: impl Fn(&Theme) -> container::Style + 'a,
) -> Element<'a, Message> {
    let thumb = container(
        space()
            .width(layout.thumb.width)
            .height(layout.thumb.height),
    )
    .style(thumb);
    let spacer = space().width(Fill);
    let content = if value {
        row![spacer, thumb]
    } else {
        row![thumb, spacer]
    };

    button::raw(content)
        .width(layout.track.width)
        .height(layout.track.height)
        .padding(layout.padding)
        .on_press_maybe(on_press)
        .style(track)
        .into()
}

#[cfg(test)]
#[path = "../../tests/src/buttons/toggle_test.rs"]
mod tests;
