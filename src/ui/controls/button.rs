//! 操作按钮统一使用同一模板，由色调区分用途。

use iced::widget::{Button, Space, button, container, image, stack, svg};
use iced::{Border, Color, Element, Length, alignment};

use super::super::theme;

/// 小型操作图标共用等比缩放与着色，SVG 轮廓由渲染器抗锯齿。
pub(in crate::ui) fn operation_icon(
    data: &'static [u8],
    size: u32,
    color: Color,
) -> svg::Svg<'static> {
    svg(svg::Handle::from_memory(data))
        .width(size)
        .height(size)
        .opacity(color.a)
        .style(move |_, _| svg::Style {
            color: Some(Color { a: 1.0, ..color }),
        })
}

/// 控件共用的图标来源；PNG 与 SVG 使用相同的容纳框并保持宽高比。
#[derive(Clone)]
pub(in crate::ui) enum Icon {
    Svg(svg::Handle),
    Png(image::Handle),
}

impl From<svg::Handle> for Icon {
    fn from(handle: svg::Handle) -> Self {
        Self::Svg(handle)
    }
}

impl Icon {
    pub(in crate::ui) fn view<'a, Message: 'a>(
        self,
        size: u32,
        opacity: f32,
    ) -> Element<'a, Message> {
        match self {
            Self::Svg(handle) => svg(handle)
                .width(size)
                .height(size)
                .content_fit(iced::ContentFit::Contain)
                .opacity(opacity)
                .into(),
            Self::Png(handle) => image(handle)
                .width(size)
                .height(size)
                .content_fit(iced::ContentFit::Contain)
                .opacity(opacity)
                .into(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(in crate::ui) enum Tone {
    Standard,
    Success,
    Outline,
    Accent,
    Navigation,
    Text,
    DangerText,
    Menu,
}

/// 默认按内容取宽；调用方可使用原生接口指定尺寸、样式和点击消息。
pub(in crate::ui) fn view<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    tone: Tone,
) -> Button<'a, Message> {
    button(content)
        .width(Length::Shrink)
        .padding(if matches!(tone, Tone::Text | Tone::DangerText) {
            [0, 0]
        } else {
            [9, 13]
        })
        .style(move |_, status| style(tone, status))
}

/// 手柄外围的图标映射按钮；选中与待应用互相独立，是否可操作由消息决定。
pub(in crate::ui) fn mapping<'a, Message: Clone + 'a>(
    icon: Icon,
    selected: bool,
    dirty: bool,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    let opacity = if on_press.is_some() { 1.0 } else { 0.4 };
    let icon = container(icon.view(32, opacity)).center(40);
    let button = button(icon)
        .width(40)
        .height(40)
        .padding(0)
        .on_press_maybe(on_press)
        .style(move |_, status| {
            let mut style = style(
                if selected {
                    Tone::Accent
                } else {
                    Tone::Standard
                },
                status,
            );
            if matches!(status, button::Status::Disabled) {
                style.background = Some(theme::panel().scale_alpha(opacity).into());
                style.border.color = theme::control_outline().scale_alpha(opacity);
            }
            style
        });
    if !dirty {
        return button.into();
    }

    let marker = container(Space::new().width(6).height(6)).style(move |_| container::Style {
        background: Some(theme::warning().scale_alpha(opacity).into()),
        border: Border {
            radius: 3.0.into(),
            ..Border::default()
        },
        ..container::Style::default()
    });
    stack![
        button,
        container(marker)
            .width(40)
            .height(40)
            .padding(3)
            .align_x(alignment::Horizontal::Right),
    ]
    .into()
}

pub(super) fn style(tone: Tone, status: button::Status) -> button::Style {
    let (background, hover, outline, text) = match tone {
        Tone::Standard => (
            Some(theme::control()),
            theme::control_hover(),
            theme::control_outline(),
            theme::text_primary(),
        ),
        Tone::Success => (
            Some(theme::success()),
            theme::success_outline(),
            theme::success_outline(),
            theme::success_foreground(),
        ),
        Tone::Outline => (
            None,
            theme::control(),
            theme::control_outline(),
            theme::text_primary(),
        ),
        Tone::Accent => (
            Some(theme::accent_background()),
            theme::accent_background(),
            theme::blue(),
            theme::blue_text(),
        ),
        Tone::Navigation => (
            Some(theme::navigation_background()),
            theme::navigation_background(),
            theme::navigation_background(),
            theme::blue_text(),
        ),
        Tone::Menu => (
            None,
            theme::control_hover(),
            Color::TRANSPARENT,
            theme::text_primary(),
        ),
        Tone::Text | Tone::DangerText => {
            (None, Color::TRANSPARENT, Color::TRANSPARENT, theme::text())
        }
    };

    let mut style = button::Style {
        background: background.map(Into::into),
        text_color: text,
        border: Border {
            color: outline,
            width: if matches!(tone, Tone::Text | Tone::DangerText | Tone::Menu) {
                0.0
            } else {
                1.0
            },
            radius: 6.0.into(),
        },
        ..button::Style::default()
    };

    match status {
        button::Status::Hovered | button::Status::Pressed
            if matches!(tone, Tone::Text | Tone::DangerText) =>
        {
            style.text_color = if matches!(tone, Tone::DangerText) {
                theme::danger()
            } else {
                theme::text_bright()
            };
        }
        button::Status::Hovered => style.background = Some(hover.into()),
        button::Status::Disabled => {
            style.background = style
                .background
                .map(|background| background.scale_alpha(0.5));
            style.text_color = style.text_color.scale_alpha(0.5);
            style.border.color = style.border.color.scale_alpha(0.5);
        }
        button::Status::Active | button::Status::Pressed => {}
    }

    style
}
