//! 操作按钮统一使用同一模板，由色调区分用途。

use iced::Border;
use iced::Color;
use iced::Element;
use iced::Length;
use iced::alignment;
use iced::widget::Button;
use iced::widget::Space;
use iced::widget::button;
use iced::widget::container;
use iced::widget::stack;

use super::super::theme;
use super::Icon;

#[derive(Debug, Clone, Copy)]
pub(in crate::ui) enum Tone {
    Standard,
    Success,
    Outline,
    Accent,
    Navigation,
    Text,
    Menu,
    ListEntry,
}

/// 默认按内容取宽；调用方可使用原生接口指定尺寸、样式和点击消息。
#[expect(clippy::disallowed_methods, reason = "公共操作按钮的原生实现")]
pub(in crate::ui) fn view<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    tone: Tone,
) -> Button<'a, Message> {
    button(content)
        .width(Length::Shrink)
        .padding(if matches!(tone, Tone::Text | Tone::ListEntry) {
            [0, 0]
        } else {
            [9, 13]
        })
        .style(move |_, status| style(tone, status))
}

/// 手柄外围的图标映射按钮；选中与待应用互相独立，是否可操作由消息决定。
#[expect(
    clippy::disallowed_methods,
    reason = "映射按钮的图标、选择状态及待保存标记由公共控件绘制"
)]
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
        Tone::Text => (None, Color::TRANSPARENT, Color::TRANSPARENT, theme::text()),
        Tone::ListEntry => {
            return button::Style {
                text_color: theme::text_primary(),
                ..button::Style::default()
            };
        }
    };

    let mut style = button::Style {
        background: background.map(Into::into),
        text_color: text,
        border: Border {
            color: outline,
            width: if matches!(tone, Tone::Text | Tone::Menu) {
                0.0
            } else {
                1.0
            },
            radius: 6.0.into(),
        },
        ..button::Style::default()
    };

    match status {
        button::Status::Hovered | button::Status::Pressed if matches!(tone, Tone::Text) => {
            style.text_color = theme::text_bright();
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
