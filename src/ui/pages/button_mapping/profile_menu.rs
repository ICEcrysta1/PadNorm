//! 左侧配置的三点展开菜单；内容通过公共弹出面板统一保留四周20px内边距。

use std::sync::OnceLock;

use iced::Element;
use iced::widget::{Space, svg};

use crate::ui::{controls, theme};

use super::Message;

pub(super) fn view(enabled: bool) -> Element<'static, Message> {
    static MORE: OnceLock<svg::Handle> = OnceLock::new();
    let trigger = controls::button(
        svg(MORE
            .get_or_init(|| svg::Handle::from_memory(include_bytes!("../../assets/ellipsis.svg")))
            .clone())
        .width(16)
        .height(16)
        .style(|_, _| svg::Style {
            color: Some(theme::axis()),
        })
        .opacity(if enabled { 1.0_f32 } else { 0.4_f32 }),
        controls::ButtonTone::Text,
    )
    .padding(6)
    .on_press_maybe(enabled.then_some(()));
    controls::popup_panel(trigger, Space::new().width(144).height(80))
}
