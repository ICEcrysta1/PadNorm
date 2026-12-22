//! 横向分段按钮，直接按调用方的选中状态绘制。

use iced::widget::container;
use iced::widget::row;
use iced::widget::text;

use crate::button;
use crate::layout::Container;
use crate::style::Style;
use crate::text::inherited_label;

/// 选项按文字宽度排列，选中状态和点击消息由调用方提供。
pub fn view<'a, Message: Clone + 'a>(
    palette: impl Into<Style>,
    items: impl IntoIterator<Item = (bool, String, Message)>,
) -> Container<'a, Message> {
    let mut palette = palette.into();
    palette.radius = palette.segment_radius;
    let dimensions = palette.dimensions;
    let buttons = items.into_iter().map(|(selected, label, message)| {
        button::view(
            palette,
            inherited_label(palette, label).wrapping(text::Wrapping::None),
            button::Tone::Outline,
        )
        .clip(true)
        .selected(selected)
        .on_press(message)
        .into()
    });
    container(row(buttons).spacing(dimensions.segmented_spacing))
        .center_y(dimensions.control_height)
}
