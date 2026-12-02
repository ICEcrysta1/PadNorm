//! 受控分段按钮、选中状态与默认外观。

use std::fmt::Display;

use iced::Border;
use iced::Fill;
use iced::Padding;
use iced::Pixels;
use iced::widget::Button;
use iced::widget::Container;
use iced::widget::Row;
use iced::widget::container;
use iced::widget::text;

use crate::button;
use crate::button::Tone;
use crate::style::Style;

#[derive(Debug, Clone, Copy)]
pub enum Appearance {
    Inset,
    Tabs,
}

/// 任意数量的选项共享布局；点击已选项仍发送消息，选中结果由调用方决定。
pub fn view<'a, T, Message>(
    palette: impl Into<Style>,
    options: &[T],
    is_selected: impl Fn(T) -> bool,
    on_press: impl Fn(T) -> Option<Message>,
    appearance: Appearance,
) -> Container<'a, Message>
where
    T: Copy + Display + 'a,
    Message: Clone + 'a,
{
    let palette = palette.into();
    let padding = palette.dimensions.segmented_padding;
    let height = match appearance {
        Appearance::Inset => (palette.dimensions.control_height - 2.0 * padding).max(0.0),
        Appearance::Tabs => palette.dimensions.segmented_tab_height,
    };
    let (text_size, line_height) = if matches!(appearance, Appearance::Tabs) {
        (palette.caption_size, palette.caption_line_height)
    } else {
        (palette.text_size, palette.text_line_height)
    };

    with_buttons(
        options.iter().copied(),
        is_selected,
        on_press,
        |option, selected| {
            button::view(
                palette,
                container(
                    text(option.to_string())
                        .font(palette.font)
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
            .height(height)
            .padding(Padding::ZERO)
            .style(move |_, status| style(palette, appearance, selected, status))
        },
        palette.dimensions.segmented_spacing,
    )
    .padding(padding)
    .style(move |_| container::Style {
        background: match appearance {
            Appearance::Inset => Some(palette.background.into()),
            Appearance::Tabs => Some(palette.panel.into()),
        },
        border: Border {
            radius: palette.segment_group_radius,
            ..Border::default()
        },
        ..container::Style::default()
    })
}

fn style(
    palette: Style,
    appearance: Appearance,
    selected: bool,
    status: button::Status,
) -> button::Style {
    let mut style = button::style(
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
    style.border.radius = palette.segment_radius;

    if matches!(status, button::Status::Disabled) {
        style.text_color = palette.text.scale_alpha(0.45);
    }

    style
}

/// 由调用方决定选中状态和点击消息。按钮等宽，点击已选中的按钮仍会发送消息。
pub fn with_buttons<'a, T: Copy, Message: Clone + 'a>(
    options: impl IntoIterator<Item = T>,
    is_selected: impl Fn(T) -> bool,
    on_press: impl Fn(T) -> Option<Message>,
    view: impl Fn(T, bool) -> Button<'a, Message>,
    spacing: impl Into<Pixels>,
) -> Container<'a, Message> {
    let buttons = options.into_iter().map(|option| {
        view(option, is_selected(option))
            .width(Fill)
            .on_press_maybe(on_press(option))
            .into()
    });
    container(Row::with_children(buttons).spacing(spacing).width(Fill)).width(Fill)
}
