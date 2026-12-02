//! 右侧栏组件，负责本区域的背景与描边。

use iced_controls::Element;
use iced_controls::layout as control_layout;

use crate::ui::theme::Palette;

pub(in crate::ui) fn view<'a, Message: 'a>(
    palette: Palette,
    content: Element<'a, Message>,
) -> Element<'a, Message> {
    control_layout::panel(palette, content, palette.panel).into()
}
