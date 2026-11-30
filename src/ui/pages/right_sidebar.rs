//! 右侧栏组件，负责本区域的背景与描边。

use iced::Element;

use crate::ui::controls;
use crate::ui::theme::Palette;

pub(in crate::ui) fn view<'a, Message: 'a>(
    palette: Palette,
    content: Element<'a, Message>,
) -> Element<'a, Message> {
    controls::panel(palette, content, palette.panel).into()
}
