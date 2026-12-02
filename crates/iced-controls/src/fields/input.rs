//! 单行文本输入的构造、字体和状态外观。

use iced::Border;
use iced::Fill;
pub use iced::widget::TextInput;
use iced::widget::text;
pub use iced::widget::text_input::Status;
pub use iced::widget::text_input::Style;

use crate::style::Style as ControlStyle;

pub fn view<'a, Message: Clone>(
    palette: impl Into<ControlStyle>,
    placeholder: &str,
    value: &str,
) -> TextInput<'a, Message> {
    let palette = palette.into();
    raw(placeholder, value)
        .width(Fill)
        .padding(palette.dimensions.input_padding)
        .font(palette.font)
        .size(palette.text_size)
        .line_height(text::LineHeight::Absolute(palette.text_line_height.into()))
        .style(move |theme, status| style(palette, theme, status))
}

pub fn style(palette: impl Into<ControlStyle>, _: &iced::Theme, status: Status) -> Style {
    let palette = palette.into();
    Style {
        background: palette.background.into(),
        border: Border {
            color: match status {
                Status::Focused { .. } => palette.blue,
                Status::Hovered => palette.outline,
                Status::Active | Status::Disabled => palette.control_outline,
            },
            width: palette.dimensions.outline_width,
            radius: palette.input_radius,
        },
        icon: palette.text,
        placeholder: palette.text,
        value: if matches!(status, Status::Disabled) {
            palette.text
        } else {
            palette.text_primary
        },
        selection: palette.accent_background,
    }
}

/// 创建使用原生文本编辑交互的单行输入。
#[expect(clippy::disallowed_methods, reason = "控件包的原生文本框入口")]
pub fn raw<'a, Message: Clone>(placeholder: &str, value: &str) -> TextInput<'a, Message> {
    TextInput::new(placeholder, value)
}

#[cfg(test)]
#[path = "../../tests/src/fields/input_test.rs"]
mod tests;
