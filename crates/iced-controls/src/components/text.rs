//! 文字、富文本和共用标签的字体与外观。

use std::borrow::Cow;

use iced::Font;
use iced::Pixels;
use iced::font::Weight;
pub use iced::widget::rich_text;
pub use iced::widget::span;
pub use iced::widget::text;

use crate::render::Renderer;
pub use crate::render::glyphs::clip_horizontal;
use crate::style::Style;

pub type Text<'a> = iced::widget::Text<'a, iced::Theme, Renderer>;

pub fn heading<'a>(
    palette: impl Into<Style>,
    value: impl Into<Cow<'a, str>>,
    size: f32,
) -> Text<'a> {
    let palette = palette.into();
    text(value.into())
        .font(Font {
            weight: Weight::Semibold,
            ..palette.font
        })
        .size(size)
        .line_height(Pixels(size))
        .color(palette.foreground)
}

pub fn label<'a>(palette: impl Into<Style>, value: impl Into<Cow<'a, str>>) -> Text<'a> {
    let palette = palette.into();
    inherited_label(palette, value).color(palette.foreground)
}

/// 沿用正文排版，颜色和透明度由父控件的当前状态提供。
pub(crate) fn inherited_label<'a>(palette: Style, value: impl Into<Cow<'a, str>>) -> Text<'a> {
    text(value.into())
        .font(palette.font)
        .size(palette.text_size)
        .line_height(Pixels(palette.text_line_height))
}

pub fn caption<'a>(palette: impl Into<Style>, value: impl Into<Cow<'a, str>>) -> Text<'a> {
    let palette = palette.into();
    text(value.into())
        .font(Font {
            weight: Weight::Normal,
            ..palette.font
        })
        .size(palette.caption_size)
        .line_height(Pixels(palette.caption_line_height))
        .color(palette.foreground_secondary)
}
