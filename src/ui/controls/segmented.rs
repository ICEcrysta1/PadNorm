//! 任意数量的分段选项；单选或多选状态均由调用方维护。

use std::fmt::Display;

use iced::Border;
use iced::Fill;
use iced::Pixels;
use iced::widget::Container;
use iced::widget::Row;
use iced::widget::button;
use iced::widget::container;
use iced::widget::text;

use super::super::theme::Palette;
use super::super::theme::{self};
use super::button as action_button;
use super::button::Tone;

#[derive(Debug, Clone, Copy)]
pub(in crate::ui) enum Appearance {
    Inset,
    Tabs,
}

/// 任意数量的选项共享布局；点击已选项仍发送消息，选中结果由调用方决定。
pub(in crate::ui) fn view<'a, T, Message>(
    palette: Palette,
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
            palette,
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
        .style(move |_, status| style(palette, appearance, selected, status))
        .into()
    });

    container(Row::with_children(options).spacing(spacing).width(Fill))
        .padding(padding)
        .width(Fill)
        .style(move |_| container::Style {
            background: match appearance {
                Appearance::Inset => Some(palette.background.into()),
                Appearance::Tabs => Some(palette.panel.into()),
            },
            border: Border {
                radius: 6.0.into(),
                ..Border::default()
            },
            ..container::Style::default()
        })
}

fn style(
    palette: Palette,
    appearance: Appearance,
    selected: bool,
    status: button::Status,
) -> button::Style {
    let mut style = action_button::style(
        palette,
        if selected {
            Tone::Accent
        } else {
            Tone::Outline
        },
        status,
    );

    let background = if selected {
        palette.control_hover
    } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
        palette.control
    } else if matches!(appearance, Appearance::Tabs) {
        palette.panel
    } else {
        palette.background
    };
    style.background = Some(background.into());
    style.text_color = if selected {
        palette.text_bright
    } else {
        palette.text
    };
    style.border.width = 0.0;
    style.border.radius = 4.0.into();

    if matches!(status, button::Status::Disabled) {
        style.text_color = palette.text.scale_alpha(0.45);
    }

    style
}
