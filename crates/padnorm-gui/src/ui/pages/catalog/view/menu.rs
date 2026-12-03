//! 左侧配置菜单；面板四周与按钮左右共用10px内边距。

use iced_controls::Element;
use iced_controls::button;
use iced_controls::button::Button;
use iced_controls::graphics;
use iced_controls::input;
use iced_controls::layout as control_layout;
use iced_controls::layout::Fill;
use iced_controls::layout::column;
use iced_controls::layout::row;
use iced_controls::popup;
use iced_controls::style::DEFAULT_POPUP_PADDING;
use iced_controls::text as control_text;
use padnorm_core::settings::is_default_profile;
use padnorm_i18n::message;

use super::super::Message;
use super::super::state::Action;
use crate::assets::action;
use crate::assets::navigation;
use crate::ui::theme::Palette;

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
    button::view(
        palette,
        row![
            graphics::operation_icon(data, 16, icon.scale_alpha(opacity)),
            control_text::label(palette, title).color(text.scale_alpha(opacity)),
        ]
        .spacing(10)
        .align_y(iced_controls::layout::Center),
        button::Tone::Menu,
    )
    .width(Fill)
    .padding([8.0, DEFAULT_POPUP_PADDING])
    .on_press_maybe(message)
}

pub(super) fn add(palette: Palette, enabled: bool) -> Element<'static, Message> {
    let trigger = button::view(
        palette,
        graphics::operation_icon(action::PLUS, 16, palette.text),
        button::Tone::Text,
    )
    .padding(6)
    .on_press_maybe(enabled.then_some(()));
    popup::panel(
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
    let trigger = button::view(
        palette,
        graphics::operation_icon(navigation::ELLIPSIS, 16, palette.axis).opacity(if enabled {
            1.0_f32
        } else {
            0.4_f32
        }),
        button::Tone::Text,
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
    popup::panel(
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
            control_layout::divider(palette),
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
    let input = input::view(palette, message::profile_name(), name)
        .id("profile-name-editor")
        .on_input(Message::ProfileName)
        .on_submit_maybe(can_submit.then_some(Message::SubmitProfileName));
    let confirm = button::view(
        palette,
        super::check_icon(16, palette.success_text).opacity(if can_submit {
            1.0_f32
        } else {
            0.4_f32
        }),
        button::Tone::Text,
    )
    .padding(6)
    .on_press_maybe(can_submit.then_some(Message::SubmitProfileName));
    let cancel = button::view(
        palette,
        graphics::operation_icon(action::X, 16, palette.danger),
        button::Tone::Text,
    )
    .padding(6)
    .on_press(Message::CancelProfile);
    row![input, confirm, cancel]
        .spacing(6)
        .align_y(iced_controls::layout::Center)
        .into()
}

#[cfg(test)]
#[path = "../../../../../tests/src/ui/pages/catalog/view/menu_test.rs"]
mod tests;
