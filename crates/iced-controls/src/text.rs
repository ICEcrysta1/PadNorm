//! 文字、富文本和共用标签的字体与外观。

use std::borrow::Cow;

use iced::Pixels;
pub use iced::widget::rich_text;
pub use iced::widget::span;
pub use iced::widget::text;

use crate::render::Renderer;
use crate::style::Style;

pub type Text<'a> = iced::widget::Text<'a, iced::Theme, Renderer>;

pub fn label<'a>(palette: impl Into<Style>, value: impl Into<Cow<'a, str>>) -> Text<'a> {
    let palette = palette.into();
    text(value.into())
        .font(palette.font)
        .size(palette.text_size)
        .line_height(Pixels(palette.text_line_height))
        .color(palette.text_primary)
}

pub fn caption<'a>(palette: impl Into<Style>, value: impl Into<Cow<'a, str>>) -> Text<'a> {
    let palette = palette.into();
    text(value.into())
        .font(palette.font)
        .size(palette.caption_size)
        .line_height(Pixels(palette.caption_line_height))
        .color(palette.secondary)
}
