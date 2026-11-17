//! 左侧配置的三点展开菜单；面板四周与按钮左右共用10px内边距。

use std::sync::OnceLock;

use iced::widget::{column, row, svg};
use iced::{Element, Fill};

use crate::ui::{controls, theme};

use super::Message;

#[derive(Debug, Clone, Copy)]
pub(in crate::ui) enum Action {
    Rename,
    Copy,
    Reset,
    Delete,
}

pub(super) fn view(name: &str, enabled: bool, can_delete: bool) -> Element<'static, Message> {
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
    let protected = name.eq_ignore_ascii_case("default.yaml");
    let item = |title, data: &'static [u8], action, allowed, danger| {
        let color = if danger {
            theme::danger()
        } else {
            theme::text_primary()
        }
        .scale_alpha(if allowed { 1.0 } else { 0.5 });
        controls::button(
            row![
                controls::operation_icon(data, 16, color),
                controls::label(title).color(color),
            ]
            .spacing(10)
            .align_y(iced::Center),
            controls::ButtonTone::Menu,
        )
        .width(Fill)
        .padding([8.0, controls::POPUP_PADDING])
        .on_press_maybe(allowed.then(|| Message::ProfileAction(name.to_owned(), action)))
    };
    controls::popup_panel(
        trigger,
        column![
            item(
                i18n!(profile_rename),
                include_bytes!("../../assets/pencil.svg"),
                Action::Rename,
                enabled && !protected,
                false
            ),
            item(
                i18n!(profile_copy),
                include_bytes!("../../assets/copy.svg"),
                Action::Copy,
                enabled,
                false
            ),
            controls::divider(),
            item(
                i18n!(profile_reset),
                include_bytes!("../../assets/rotate-ccw.svg"),
                Action::Reset,
                enabled,
                false
            ),
            item(
                i18n!(profile_delete),
                include_bytes!("../../assets/trash.svg"),
                Action::Delete,
                enabled && !protected && can_delete,
                true
            ),
        ]
        .spacing(4)
        .width(164),
    )
}

pub(super) fn editor<'a>(name: &'a str, enabled: bool, busy: bool) -> Element<'a, Message> {
    static CANCEL: OnceLock<svg::Handle> = OnceLock::new();
    let can_submit = enabled && !name.trim().is_empty();
    let input = controls::input(i18n!(profile_name), name)
        .id("profile-name-editor")
        .on_input_maybe((!busy).then_some(Message::ProfileName))
        .on_submit_maybe(can_submit.then_some(Message::SubmitProfileName));
    let confirm = controls::button(
        super::check_icon()
            .width(16)
            .height(16)
            .style(|_, _| svg::Style {
                color: Some(theme::success_text()),
            })
            .opacity(if can_submit { 1.0_f32 } else { 0.4_f32 }),
        controls::ButtonTone::Text,
    )
    .padding(6)
    .on_press_maybe(can_submit.then_some(Message::SubmitProfileName));
    let cancel = controls::button(
        svg(CANCEL
            .get_or_init(|| svg::Handle::from_memory(include_bytes!("../../assets/x.svg")))
            .clone())
        .width(16)
        .height(16)
        .style(|_, _| svg::Style {
            color: Some(theme::danger()),
        })
        .opacity(if busy { 0.4_f32 } else { 1.0_f32 }),
        controls::ButtonTone::Text,
    )
    .padding(6)
    .on_press_maybe((!busy).then_some(Message::CancelProfile));
    row![input, confirm, cancel]
        .spacing(6)
        .align_y(iced::Center)
        .into()
}

#[cfg(test)]
#[path = "../../../../tests/src/ui/pages/button_mapping/profile_menu_test.rs"]
mod tests;
