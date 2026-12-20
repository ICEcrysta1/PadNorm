//! 按钮构造、状态外观及带指示标记的图标按钮。

use iced::Border;
use iced::Color;
use iced::Length;
use iced::Padding;
use iced::alignment;
pub use iced::widget::button::Status;
pub use iced::widget::button::Style;
use iced::widget::container;
use iced::widget::stack;

use crate::Element;
use crate::graphics::Icon;
use crate::layout::space;
use crate::render::Renderer;
use crate::style::Style as ControlStyle;

pub type Button<'a, Message> = iced::widget::Button<'a, Message, iced::Theme, Renderer>;

#[derive(Debug, Clone, Copy)]
pub enum Tone {
    Standard,
    Success,
    Icon,
    WarningOutline,
    Outline,
    Accent,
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

/// 小图标按钮只在悬浮时显示圆形底色，点击范围始终为完整的正方形。
pub fn compact<'a, Message: 'a>(
    palette: impl Into<ControlStyle>,
    icon: impl Into<Element<'a, Message>>,
    size: f32,
) -> Button<'a, Message> {
    let palette = palette.into();
    raw(container(icon).center(size))
        .padding(Padding::ZERO)
        .style(move |_, status| compact_style(palette, size, status))
}

fn compact_style(palette: ControlStyle, size: f32, status: Status) -> Style {
    let hovered = status == Status::Hovered;
    Style {
        background: hovered.then_some(palette.control.into()),
        text_color: if hovered {
            palette.text_primary
        } else {
            palette.secondary
        },
        border: Border::default().rounded(size / 2.0),
        ..Style::default()
    }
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

fn style(palette: ControlStyle, tone: Tone, status: Status) -> Style {
    let (background, outline, text) = match tone {
        Tone::Standard => (
            Some(palette.control),
            palette.control_outline,
            palette.text_primary,
        ),
        Tone::Success => (
            Some(palette.success),
            Color::TRANSPARENT,
            palette.success_foreground,
        ),
        Tone::Icon => (None, palette.control_outline, palette.secondary),
        Tone::WarningOutline => (None, palette.warning, palette.warning_text),
        Tone::Outline => (None, palette.control_outline, palette.text_primary),
        Tone::Accent => (
            Some(palette.accent_background),
            palette.blue,
            palette.blue_text,
        ),
        Tone::Menu | Tone::ListEntry => (None, Color::TRANSPARENT, palette.text_primary),
        Tone::Text => (None, Color::TRANSPARENT, palette.secondary),
    };

    let mut style = Style {
        background: background.map(Into::into),
        text_color: text,
        border: Border {
            color: outline,
            width: if outline == Color::TRANSPARENT {
                0.0
            } else {
                palette.dimensions.outline_width
            },
            radius: palette.radius,
        },
        ..Style::default()
    };

    match (tone, status) {
        (Tone::Text, Status::Hovered | Status::Pressed) => {
            style.text_color = palette.text_bright;
        }
        (Tone::Standard, Status::Hovered) => style.border.color = palette.outline,
        (Tone::Success, Status::Hovered) => style.background = Some(palette.success_outline.into()),
        (Tone::Icon, Status::Hovered) => {
            style.background = Some(palette.control.into());
            style.border.width = 0.0;
            style.text_color = palette.text_bright;
        }
        (Tone::WarningOutline | Tone::Outline | Tone::Menu, Status::Hovered) => {
            style.background = Some(palette.control.into());
        }
        (_, Status::Disabled) => {
            style.background = style
                .background
                .map(|background| background.scale_alpha(0.5));
            style.text_color = palette.secondary;
            style.border.color = style.border.color.scale_alpha(0.5);
        }
        _ => {}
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
