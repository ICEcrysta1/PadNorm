//! 手柄图上的映射按钮与未保存标记。

use iced::Border;
use iced::alignment;
use iced::widget::container;
use iced::widget::stack;

use super::button::Status;
use super::button::Style;
use super::button::raw;
use crate::Element;
use crate::graphics::Icon;
use crate::layout::space;
use crate::style::Style as ControlStyle;

/// 手柄外围的图标映射按钮；选中与待应用互相独立，是否可操作由消息决定。
pub fn mapping<'a, Message: Clone + 'a>(
    palette: impl Into<ControlStyle>,
    icon: Icon,
    selected: bool,
    dirty: bool,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    let palette = palette.into();
    let dimensions = palette.dimensions;
    let size = dimensions.mapping_button_size;
    let opacity = if on_press.is_some() { 1.0 } else { 0.4 };
    let icon = container(icon.view(dimensions.mapping_icon_size, opacity)).center(size);
    let button = raw(icon)
        .width(size)
        .height(size)
        .selected(selected && on_press.is_some())
        .on_press_maybe(on_press)
        .style(move |status| {
            let (background, outline) = match status {
                Status::Disabled | Status::Idle | Status::Child { .. } => {
                    (palette.panel, palette.outline_secondary)
                }
                Status::Hovered | Status::Pressed => (palette.control_hover, palette.outline),
                Status::Selected => (palette.control, palette.accent),
            };
            Style {
                background: Some(background.scale_alpha(opacity).into()),
                border: Border {
                    color: outline.scale_alpha(opacity),
                    width: dimensions.outline_width,
                    radius: palette.radius,
                },
                ..Style::default()
            }
        });
    if !dirty {
        return button.into();
    }
    let marker = container(
        space()
            .width(dimensions.indicator_size)
            .height(dimensions.indicator_size),
    )
    .style(move |_| container::Style {
        background: Some(palette.warning.scale_alpha(opacity).into()),
        border: Border {
            radius: palette.radius,
            ..Border::default()
        },
        ..container::Style::default()
    });
    stack![
        button,
        container(marker)
            .width(size)
            .height(size)
            .padding(dimensions.indicator_inset)
            .align_x(alignment::Horizontal::Right),
    ]
    .into()
}

#[cfg(test)]
#[path = "../../tests/src/buttons/mapping_test.rs"]
mod tests;
