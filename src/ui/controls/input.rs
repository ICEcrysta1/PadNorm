//! 单行文本输入外观，不承担色值等业务数据的解析和校验。

use iced::widget::{Space, TextInput, container, row, stack, text, text_input};
use iced::{Border, Color, Element, Fill, Padding, alignment};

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
        background: theme::BACKGROUND.into(),
        border: Border {
            color: match status {
                text_input::Status::Focused { .. } => theme::BLUE,
                text_input::Status::Hovered => theme::OUTLINE,
                text_input::Status::Active | text_input::Status::Disabled => theme::CONTROL_OUTLINE,
            },
            width: 1.0,
            radius: 6.0.into(),
        },
        icon: theme::TEXT,
        placeholder: theme::TEXT,
        value: if matches!(status, text_input::Status::Disabled) {
            theme::TEXT
        } else {
            theme::TEXT_PRIMARY
        },
        selection: theme::ACCENT_BACKGROUND,
    }
}

/// 色块和取色入口围绕原生输入框布局；色值校验与取色动作由调用方处理。
/// `picker` 放入 14×14 区域，调用方提供无额外内边距的图标按钮。
pub(in crate::ui) fn color_input<'a, Message: Clone + 'a>(
    value: &str,
    swatch: Color,
    on_input: impl Fn(String) -> Message + 'a,
    picker: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let input = input("#RRGGBB", value)
        // 给两侧控件及 8px 间距留位，长文本及光标不会被覆盖。
        .padding(Padding {
            left: 34.0,
            right: 32.0,
            ..Padding::from([9, 10])
        })
        .on_input(on_input);
    let swatch = container(Space::new().width(16).height(16)).style(move |_| container::Style {
        background: Some(swatch.into()),
        border: Border {
            radius: 3.0.into(),
            ..Border::default()
        },
        ..container::Style::default()
    });
    let adornments = container(
        row![
            swatch,
            Space::new().width(Fill),
            container(picker).width(14).height(14),
        ]
        .align_y(alignment::Vertical::Center)
        .width(Fill)
        .height(Fill),
    )
    .padding([0, 10])
    .width(Fill)
    .height(Fill);

    stack![input, adornments].into()
}
