//! 任意数量的分段选项；单选或多选状态均由调用方维护。

use std::fmt::Display;

use iced::widget::{Container, Row, button, container, text};
use iced::{Border, Fill, Pixels};

use super::super::theme;
use super::button::{self as action_button, Tone};

#[derive(Debug, Clone, Copy)]
pub(in crate::ui) enum Appearance {
    Inset,
    Outlined,
    Tabs,
}

/// 任意数量的选项共享布局；点击已选项仍发送消息，选中结果由调用方决定。
pub(in crate::ui) fn view<'a, T, Message>(
    options: &[T],
    is_selected: impl Fn(T) -> bool,
    on_press: impl Fn(T) -> Option<Message>,
    appearance: Appearance,
) -> Container<'a, Message>
where
    T: Copy + Display + 'a,
    Message: Clone + 'a,
{
    let (padding, spacing, height) = match appearance {
        Appearance::Inset => (3, 3, theme::CONTROL_HEIGHT - 6.0),
        Appearance::Outlined => (0, 4, theme::CONTROL_HEIGHT),
        Appearance::Tabs => (3, 3, 30.0),
    };
    let (text_size, line_height) = if matches!(appearance, Appearance::Tabs) {
        (theme::CAPTION_SIZE, theme::CAPTION_LINE_HEIGHT)
    } else {
        (theme::TEXT_SIZE, theme::TEXT_LINE_HEIGHT)
    };

    let options = options.iter().copied().map(|option| {
        let selected = is_selected(option);
        action_button::view(
            container(
                text(option.to_string())
                    .font(theme::FONT)
                    .size(text_size)
                    .line_height(Pixels(line_height)),
            )
            .center(Fill),
            if selected {
                Tone::Accent
            } else {
                Tone::Outline
            },
        )
        .width(Fill)
        .height(height)
        .padding(0)
        .on_press_maybe(on_press(option))
        .style(move |_, status| style(appearance, selected, status))
        .into()
    });

    container(Row::with_children(options).spacing(spacing).width(Fill))
        .padding(padding)
        .width(Fill)
        .style(move |_| container::Style {
            background: match appearance {
                Appearance::Inset => Some(theme::background().into()),
                Appearance::Tabs => Some(theme::panel().into()),
                Appearance::Outlined => None,
            },
            border: Border {
                radius: 6.0.into(),
                ..Border::default()
            },
            ..container::Style::default()
        })
}

fn style(appearance: Appearance, selected: bool, status: button::Status) -> button::Style {
    let mut style = action_button::style(
        if selected {
            Tone::Accent
        } else {
            Tone::Outline
        },
        status,
    );

    match appearance {
        Appearance::Inset | Appearance::Tabs => {
            let background = if selected {
                theme::control_hover()
            } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                theme::control()
            } else if matches!(appearance, Appearance::Tabs) {
                theme::panel()
            } else {
                theme::background()
            };
            style.background = Some(background.into());
            style.text_color = if selected {
                theme::text_bright()
            } else {
                theme::text()
            };
            style.border.width = 0.0;
            style.border.radius = 4.0.into();
        }
        Appearance::Outlined => {
            if selected {
                style.border.color = theme::blue();
            } else {
                style.text_color = theme::text();
                if matches!(status, button::Status::Active) {
                    style.background = Some(theme::background().into());
                }
            }
            style.border.radius = 5.0.into();
        }
    }

    if matches!(status, button::Status::Disabled) {
        style.text_color = theme::text().scale_alpha(0.45);
    }

    style
}
