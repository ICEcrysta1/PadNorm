//! 受控开关的轨道、滑块、状态外观与点击交互。

use iced::Border;
use iced::Element;
use iced::Fill;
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
    let dimensions = palette.dimensions;
    let enabled = on_press.is_some();
    let opacity = if enabled { 1.0 } else { 0.45 };
    // 用按钮组合使轨道与滑块可以独立设置宽高。
    let thumb = container(
        space()
            .width(dimensions.toggle_thumb_size.width)
            .height(dimensions.toggle_thumb_size.height),
    )
    .style(move |_| container::Style {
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
    });
    let spacer = space().width(Fill);
    let content = if value {
        row![spacer, thumb]
    } else {
        row![thumb, spacer]
    };

    button::raw(content)
        .width(dimensions.toggle_track_size.width)
        .height(dimensions.toggle_track_size.height)
        .padding(dimensions.toggle_padding)
        .on_press_maybe(on_press)
        .style(move |_, status| {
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
        })
        .into()
}

#[cfg(test)]
#[path = "../../tests/src/buttons/toggle_test.rs"]
mod tests;
