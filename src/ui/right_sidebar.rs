//! 右侧栏组件，负责本区域的背景与描边。

use iced::Element;

use super::controls;
use super::theme;

pub(super) fn view<'a, Message: 'a>(content: Element<'a, Message>) -> Element<'a, Message> {
    controls::panel(content, theme::panel()).into()
}
