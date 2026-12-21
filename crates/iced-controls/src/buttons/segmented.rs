//! 横向分段按钮，直接按调用方的选中状态绘制。

use iced::Color;
use iced::widget::container;
use iced::widget::row;
use iced::widget::text;

use crate::button;
use crate::layout::Container;
use crate::style::Style;

/// 选项按文字宽度排列，选中状态和点击消息由调用方提供。
pub fn view<'a, Message: Clone + 'a>(
    palette: impl Into<Style>,
    items: impl IntoIterator<Item = (bool, String, Message)>,
) -> Container<'a, Message> {
    let palette = palette.into();
    let dimensions = palette.dimensions;
    let buttons = items.into_iter().map(|(selected, label, message)| {
        button::raw(
            crate::text::label(palette, label)
                .wrapping(text::Wrapping::None)
                .color_maybe(None::<Color>),
        )
        .padding(dimensions.button_padding)
        .clip(true)
        .selected(selected)
        .on_press(message)
        .style(move |status| {
            let mut style = button::selectable_style(palette, status);
            style.border.radius = palette.segment_radius;
            style
        })
        .into()
    });
    container(row(buttons).spacing(dimensions.segmented_spacing))
        .center_y(dimensions.control_height)
}
