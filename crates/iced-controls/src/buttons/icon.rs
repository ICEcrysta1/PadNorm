//! 紧凑图标按钮与占满标题栏高度的窗口按钮。

use std::time::Instant;

use iced::Animation;
use iced::Color;
use iced::Fill;
use iced::Font;
use iced::Pixels;
use iced::widget::container;
use iced::widget::mouse_area;
use iced::widget::text;

use super::button;
use super::navigation;
use crate::Element;
use crate::graphics::operation_icon;
use crate::style::Style;

pub fn icon<'a, Message: 'a>(
    palette: impl Into<Style>,
    data: &'static [u8],
) -> button::Button<'a, Message> {
    let palette = palette.into();
    compact(
        palette,
        operation_icon(data, palette.dimensions.icon_size, None),
    )
}

pub fn compact<'a, Message: 'a>(
    palette: impl Into<Style>,
    icon: impl Into<Element<'a, Message>>,
) -> button::Button<'a, Message> {
    let palette = palette.into();
    button::raw(container(icon).center(Fill))
        .width(24)
        .height(24)
        .padding(palette.dimensions.compact_spacing)
        .style(move |status| style(palette, status))
}

pub(super) fn style(palette: Style, status: button::Status) -> button::Style {
    let mut style = navigation::style(palette, status);
    style.background = status.highlighted().then_some(palette.control.into());
    style
}

/// 窗口按钮的字形尺寸与状态配色由调用方提供。
pub struct Caption {
    pub font: Font,
    pub icon_size: f32,
    pub width: f32,
    pub background: Color,
    pub highlight: Option<Color>,
    pub hover_alpha: f32,
    pub pressed_alpha: f32,
    pub inactive_alpha: f32,
    pub focused: bool,
}

/// 松手时确认操作，系统捕获指针时仍可通过回调显示按下状态。
pub fn caption<'a, Message: Clone + 'a>(
    glyph: &'a str,
    appearance: Caption,
    hover: &'a Animation<bool>,
    is_pressed: impl Fn() -> bool + 'a,
    on_release: Message,
    on_hover: impl Fn(bool) -> Message,
) -> Element<'a, Message> {
    let contrast = |color: Color| {
        if color.relative_luminance() > 0.179 {
            Color::BLACK
        } else {
            Color::WHITE
        }
    };
    let ink = contrast(appearance.background);
    let active_ink = appearance.highlight.map_or(ink, contrast);
    let highlight = appearance.highlight.unwrap_or(ink);
    let icon = text(glyph)
        .font(appearance.font)
        .size(appearance.icon_size)
        .line_height(Pixels(appearance.icon_size));
    let button = button::raw(container(icon).center(Fill))
        .width(appearance.width)
        .height(Fill)
        .style(move |status| {
            let progress = hover.interpolate(0.0_f32, 1.0, Instant::now());
            let pressed = status == button::Status::Pressed
                || (status == button::Status::Hovered && is_pressed());
            let background = highlight.scale_alpha(if pressed {
                appearance.pressed_alpha
            } else {
                appearance.hover_alpha * progress
            });
            let foreground = if pressed || progress > 0.5 {
                active_ink
            } else {
                ink
            };
            let opacity = if appearance.focused || pressed {
                1.0
            } else {
                appearance.inactive_alpha + (1.0 - appearance.inactive_alpha) * progress
            };
            button::Style {
                background: Some(background.into()),
                text_color: foreground.scale_alpha(opacity),
                ..button::Style::default()
            }
        })
        .on_release(on_release);
    mouse_area(button)
        .on_enter(on_hover(true))
        .on_exit(on_hover(false))
        .into()
}
