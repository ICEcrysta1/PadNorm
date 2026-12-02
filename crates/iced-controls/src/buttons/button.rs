//! 按钮构造、状态外观及带指示标记的图标按钮。

use iced::Border;
use iced::Color;
use iced::Element;
use iced::Length;
use iced::Padding;
use iced::alignment;
pub use iced::widget::button::Button;
pub use iced::widget::button::Status;
pub use iced::widget::button::Style;
use iced::widget::container;
use iced::widget::stack;

use crate::graphics::Icon;
use crate::layout::space;
use crate::style::Style as ControlStyle;

#[derive(Debug, Clone, Copy)]
pub enum Tone {
    Standard,
    Success,
    SuccessOutline,
    WarningOutline,
    Outline,
    Accent,
    Navigation,
    Text,
    Menu,
    ListEntry,
}

/// 默认按内容取宽；调用方可使用原生接口指定尺寸、样式和点击消息。
pub fn view<'a, Message: 'a>(
    palette: impl Into<ControlStyle>,
    content: impl Into<Element<'a, Message>>,
    tone: Tone,
) -> Button<'a, Message> {
    let palette = palette.into();
    raw(content)
        .width(Length::Shrink)
        .padding(if matches!(tone, Tone::Text | Tone::ListEntry) {
            palette.dimensions.text_button_padding
        } else {
            palette.dimensions.button_padding
        })
        .style(move |_, status| style(palette, tone, status))
}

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
        .padding(Padding::ZERO)
        .on_press_maybe(on_press)
        .style(move |_, status| {
            let mut style = style(
                palette,
                if selected {
                    Tone::Accent
                } else {
                    Tone::Standard
                },
                status,
            );
            if matches!(status, Status::Disabled) {
                style.background = Some(palette.panel.scale_alpha(opacity).into());
                style.border.color = palette.control_outline.scale_alpha(opacity);
            }
            style
        });
    let marker = container(
        space()
            .width(dimensions.indicator_size)
            .height(dimensions.indicator_size),
    )
    .style(move |_| container::Style {
        background: dirty.then(|| palette.warning.scale_alpha(opacity).into()),
        border: Border {
            radius: palette.indicator_radius,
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

pub(super) fn style(palette: ControlStyle, tone: Tone, status: Status) -> Style {
    let (background, hover, outline, text) = match tone {
        Tone::Standard => (
            Some(palette.control),
            palette.control_hover,
            palette.control_outline,
            palette.text_primary,
        ),
        Tone::Success => (
            Some(palette.success),
            palette.success_outline,
            palette.success_outline,
            palette.success_foreground,
        ),
        Tone::SuccessOutline => (
            Some(palette.control),
            palette.control_hover,
            palette.success_outline,
            palette.success_text,
        ),
        Tone::WarningOutline => (None, palette.control, palette.warning, palette.warning_text),
        Tone::Outline => (
            None,
            palette.control,
            palette.control_outline,
            palette.text_primary,
        ),
        Tone::Accent => (
            Some(palette.accent_background),
            palette.accent_background,
            palette.blue,
            palette.blue_text,
        ),
        Tone::Navigation => (
            Some(palette.navigation_background),
            palette.navigation_background,
            palette.navigation_background,
            palette.blue_text,
        ),
        Tone::Menu => (
            None,
            palette.control_hover,
            Color::TRANSPARENT,
            palette.text_primary,
        ),
        Tone::Text => (None, Color::TRANSPARENT, Color::TRANSPARENT, palette.text),
        Tone::ListEntry => {
            return Style {
                text_color: palette.text_primary,
                ..Style::default()
            };
        }
    };

    let mut style = Style {
        background: background.map(Into::into),
        text_color: text,
        border: Border {
            color: outline,
            width: if matches!(tone, Tone::Text | Tone::Menu) {
                0.0
            } else {
                palette.dimensions.outline_width
            },
            radius: palette.button_radius,
        },
        ..Style::default()
    };

    match status {
        Status::Hovered | Status::Pressed if matches!(tone, Tone::Text) => {
            style.text_color = palette.text_bright;
        }
        Status::Hovered => style.background = Some(hover.into()),
        Status::Disabled => {
            style.background = style
                .background
                .map(|background| background.scale_alpha(0.5));
            style.text_color = style.text_color.scale_alpha(0.5);
            style.border.color = style.border.color.scale_alpha(0.5);
        }
        Status::Active | Status::Pressed => {}
    }

    style
}

/// 创建可继续设置尺寸、消息和状态样式的按钮。
#[expect(clippy::disallowed_methods, reason = "控件包的原生按钮入口")]
pub(crate) fn raw<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
) -> Button<'a, Message> {
    Button::new(content)
}

#[cfg(test)]
#[path = "../../tests/src/buttons/button_test.rs"]
mod tests;
