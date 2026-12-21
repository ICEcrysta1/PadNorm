//! 左侧配置菜单。

use iced_controls::Element;
use iced_controls::button;
use iced_controls::button::MenuTone;
use iced_controls::graphics;
use iced_controls::input;
use iced_controls::layout as control_layout;
use iced_controls::layout::column;
use iced_controls::layout::row;
use iced_controls::popup;
use padnorm_core::settings::is_default_profile;
use padnorm_i18n::message;

use super::Message;
use super::state::Action;
use crate::assets::action;
use crate::assets::navigation;
use crate::ui::app::theme::ICON_SIZE;
use crate::ui::app::theme::ITEM_SPACING;
use crate::ui::app::theme::Palette;

pub(super) fn add(palette: Palette, enabled: bool) -> Element<'static, Message> {
    let items = move |opacity| {
        let palette = palette.scale_alpha(opacity);
        column![
            button::menu_item(
                palette,
                Some(action::PLUS),
                message::profile_add(),
                MenuTone::Normal
            )
            .on_press(Message::NewProfile),
            button::menu_item(
                palette,
                Some(action::DOWNLOAD),
                message::profile_import(),
                MenuTone::Normal
            )
            .on_press(Message::ImportProfile),
        ]
        .spacing(ITEM_SPACING)
        .width(164)
    };
    popup::panel(palette, button::icon(palette, action::PLUS), enabled, items)
}

pub(super) fn view(
    palette: Palette,
    name: &str,
    enabled: bool,
    can_delete: bool,
) -> Element<'_, Message> {
    let protected = is_default_profile(name);
    let items = move |opacity| {
        let palette = palette.scale_alpha(opacity);
        let action_item = |title, data, action, allowed: bool| {
            let tone = if matches!(action, Action::Delete) {
                MenuTone::Danger
            } else {
                MenuTone::Normal
            };
            button::menu_item(palette, Some(data), title, tone).on_press_maybe(
                (enabled && allowed).then(|| Message::ProfileAction(name.to_owned(), action)),
            )
        };
        column![
            action_item(
                message::profile_rename(),
                action::PENCIL,
                Action::Rename,
                !protected
            ),
            action_item(message::profile_copy(), action::COPY, Action::Copy, true),
            action_item(
                message::profile_export(),
                action::EXPORT,
                Action::Export,
                true
            ),
            control_layout::divider(palette),
            action_item(
                message::profile_reset(),
                action::ROTATE_CCW,
                Action::Reset,
                true
            ),
            action_item(
                message::profile_delete(),
                action::TRASH,
                Action::Delete,
                !protected && can_delete
            ),
        ]
        .spacing(ITEM_SPACING)
        .width(164)
    };
    popup::panel(
        palette,
        button::icon(palette, navigation::ELLIPSIS),
        enabled,
        items,
    )
}

pub(super) fn editor<'a>(palette: Palette, name: &'a str, enabled: bool) -> Element<'a, Message> {
    let can_submit = enabled && !name.trim().is_empty();
    let input = input::view(palette, message::profile_name(), name, |input| {
        input
            .id("profile-name-editor")
            .on_input(Message::ProfileName)
            .on_submit_maybe(can_submit.then_some(Message::SubmitProfileName))
    });
    let check = graphics::operation_icon(
        action::CHECK,
        ICON_SIZE,
        can_submit.then_some(palette.success_text),
    );
    let confirm = button::compact(palette, check)
        .on_press_maybe(can_submit.then_some(Message::SubmitProfileName));
    let cancel = button::compact(
        palette,
        graphics::operation_icon(action::X, ICON_SIZE, palette.danger),
    )
    .on_press(Message::CancelProfile);
    row![input, confirm, cancel]
        .spacing(ITEM_SPACING)
        .align_y(iced_controls::layout::Center)
        .into()
}

#[cfg(test)]
#[path = "../../../../tests/src/ui/pages/catalog/menu_test.rs"]
mod tests;
