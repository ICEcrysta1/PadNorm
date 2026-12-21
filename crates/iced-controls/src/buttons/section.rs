//! 折叠标题的整行背景包含右侧操作，子按钮独立响应。

use std::borrow::Cow;
use std::cell::Cell;
use std::rc::Rc;

use iced::Center;
use iced::Color;
use iced::Fill;
use iced::widget::row;

use super::navigation;
use crate::Element;
use crate::graphics::Arrow;
use crate::style::Style;
use crate::text::label;

pub(crate) fn section<'a, M: Clone + 'a>(
    palette: Style,
    title: Cow<'a, str>,
    progress: &Rc<Cell<f32>>,
    on_toggle: M,
    action: Option<Element<'a, M>>,
) -> Element<'a, M> {
    let dim = palette.dimensions;
    let title = row![
        label(palette, title).color_maybe(None::<Color>),
        Arrow::Section.view(palette, progress)
    ]
    .spacing(dim.content_spacing)
    .align_y(Center)
    .width(Fill);
    navigation::row_button(palette, false, title, action, dim.section_padding)
        .on_press(on_toggle)
        .into()
}
