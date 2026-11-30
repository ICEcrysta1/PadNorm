//! 左侧配置菜单；面板四周与按钮左右共用10px内边距。

use crate::i18n::message;
use iced::Element;
use iced::Fill;
use iced::widget::Button;
use iced::widget::column;
use iced::widget::row;

use crate::assets::action;
use crate::assets::navigation;
use crate::settings::is_default_profile;
use crate::ui::controls;
use crate::ui::theme::Palette;

use super::Message;

#[derive(Debug, Clone, Copy)]
pub(in crate::ui) enum Action {
    Rename,
    Copy,
    Export,
    Reset,
    Delete,
}

fn item(
    palette: Palette,
    title: &'static str,
    data: &'static [u8],
    message: Option<Message>,
    danger: bool,
) -> Button<'static, Message> {
    let (icon, text) = if danger {
        (palette.danger, palette.danger_text)
    } else {
        (palette.text_primary, palette.text_primary)
    };
    let opacity = if message.is_some() { 1.0 } else { 0.5 };
    controls::button(
        palette,
        row![
            controls::operation_icon(data, 16, icon.scale_alpha(opacity)),
            controls::label(palette, title).color(text.scale_alpha(opacity)),
        ]
        .spacing(10)
        .align_y(iced::Center),
        controls::ButtonTone::Menu,
    )
    .width(Fill)
    .padding([8.0, controls::POPUP_PADDING])
    .on_press_maybe(message)
}

pub(super) fn add(palette: Palette, enabled: bool) -> Element<'static, Message> {
    let trigger = controls::button(
        palette,
        controls::operation_icon(action::PLUS, 16, palette.text),
        controls::ButtonTone::Text,
    )
    .padding(6)
    .on_press_maybe(enabled.then_some(()));
    controls::popup_panel(
        palette,
        trigger,
        column![
            item(
                palette,
                message::profile_add(),
                action::PLUS,
                Some(Message::NewProfile),
                false
            ),
            item(
                palette,
                message::profile_import(),
                action::DOWNLOAD,
                Some(Message::ImportProfile),
                false
            ),
        ]
        .spacing(4)
        .width(164),
    )
}

pub(super) fn view(
    palette: Palette,
    name: &str,
    enabled: bool,
    can_delete: bool,
) -> Element<'static, Message> {
    let trigger = controls::button(
        palette,
        controls::operation_icon(navigation::ELLIPSIS, 16, palette.axis).opacity(if enabled {
            1.0_f32
        } else {
            0.4_f32
        }),
        controls::ButtonTone::Text,
    )
    .padding(6)
    .on_press_maybe(enabled.then_some(()));
    let protected = is_default_profile(name);
    let action_item = |title, data, action, allowed: bool, danger| {
        item(
            palette,
            title,
            data,
            allowed.then(|| Message::ProfileAction(name.to_owned(), action)),
            danger,
        )
    };
    controls::popup_panel(
        palette,
        trigger,
        column![
            action_item(
                message::profile_rename(),
                action::PENCIL,
                Action::Rename,
                enabled && !protected,
                false
            ),
            action_item(
                message::profile_copy(),
                action::COPY,
                Action::Copy,
                enabled,
                false
            ),
            action_item(
                message::profile_export(),
                action::EXPORT,
                Action::Export,
                enabled,
                false
            ),
            controls::divider(palette),
            action_item(
                message::profile_reset(),
                action::ROTATE_CCW,
                Action::Reset,
                enabled,
                false
            ),
            action_item(
                message::profile_delete(),
                action::TRASH,
                Action::Delete,
                enabled && !protected && can_delete,
                true
            ),
        ]
        .spacing(4)
        .width(164),
    )
}

pub(super) fn editor<'a>(palette: Palette, name: &'a str, enabled: bool) -> Element<'a, Message> {
    let can_submit = enabled && !name.trim().is_empty();
    let input = controls::input(palette, message::profile_name(), name)
        .id("profile-name-editor")
        .on_input(Message::ProfileName)
        .on_submit_maybe(can_submit.then_some(Message::SubmitProfileName));
    let confirm = controls::button(
        palette,
        super::check_icon(16, palette.success_text).opacity(if can_submit {
            1.0_f32
        } else {
            0.4_f32
        }),
        controls::ButtonTone::Text,
    )
    .padding(6)
    .on_press_maybe(can_submit.then_some(Message::SubmitProfileName));
    let cancel = controls::button(
        palette,
        controls::operation_icon(action::X, 16, palette.danger),
        controls::ButtonTone::Text,
    )
    .padding(6)
    .on_press(Message::CancelProfile);
    row![input, confirm, cancel]
        .spacing(6)
        .align_y(iced::Center)
        .into()
}

#[cfg(test)]
#[path = "../../../tests/src/ui/catalog/profile_menu_test.rs"]
mod tests;
