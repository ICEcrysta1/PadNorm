//! 单行文本输入外观，不承担色值等业务数据的解析和校验。

use iced::widget::{TextInput, text, text_input};
use iced::{Border, Fill};

use super::super::theme;

pub(in crate::ui) fn input<'a, Message: Clone>(
    placeholder: &str,
    value: &str,
) -> TextInput<'a, Message> {
    text_input(placeholder, value)
        .width(Fill)
        .padding([9, 10])
        .font(theme::FONT)
        .size(theme::TEXT_SIZE)
        .line_height(text::LineHeight::Absolute(theme::TEXT_LINE_HEIGHT.into()))
        .style(style)
}

pub(in crate::ui) fn style(_: &iced::Theme, status: text_input::Status) -> text_input::Style {
    text_input::Style {
        background: theme::background().into(),
        border: Border {
            color: match status {
                text_input::Status::Focused { .. } => theme::blue(),
                text_input::Status::Hovered => theme::outline(),
                text_input::Status::Active | text_input::Status::Disabled => {
                    theme::control_outline()
                }
            },
            width: 1.0,
            radius: 6.0.into(),
        },
        icon: theme::text(),
        placeholder: theme::text(),
        value: if matches!(status, text_input::Status::Disabled) {
            theme::text()
        } else {
            theme::text_primary()
        },
        selection: theme::accent_background(),
    }
}
