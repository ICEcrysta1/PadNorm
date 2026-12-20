//! 左侧配置菜单。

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
use iced_controls::style::Color;
use iced_controls::style::Style;
use iced_controls::text as control_text;
use padnorm_core::settings::is_default_profile;
use padnorm_i18n::message;

use super::Message;
use super::state::Action;
use crate::assets::action;
use crate::assets::navigation;
use crate::ui::app::theme::ICON_SIZE;
use crate::ui::app::theme::ITEM_SPACING;
use crate::ui::app::theme::POPUP_PADDING;
use crate::ui::app::theme::Palette;

fn item(
    palette: Palette,
    title: &'static str,
    data: &'static [u8],
    message: Option<Message>,
    danger: bool,
) -> Button<'static, Message> {
    let mut style = Style::from(palette);
    let mut icon = graphics::operation_icon(data, ICON_SIZE, None);
    if danger && message.is_some() {
        style.text_primary = palette.danger_text;
        icon = icon.color(palette.danger);
    }
    button::view(
        style,
        row![
            icon,
            control_text::label(palette, title).color_maybe(None::<Color>),
        ]
        .spacing(10)
        .align_y(iced_controls::layout::Center),
        button::Tone::Menu,
    )
    .width(Fill)
    .padding([8.0, POPUP_PADDING])
    .on_press_maybe(message)
}

pub(super) fn add(palette: Palette, enabled: bool) -> Element<'static, Message> {
    let items = move |opacity| {
        let palette = palette.scale_alpha(opacity);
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
        .spacing(ITEM_SPACING)
        .width(164)
    };
    popup::panel(
        palette,
        graphics::operation_icon(action::PLUS, ICON_SIZE, None),
        8,
        enabled,
        items,
    )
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
        let action_item = |title, data, action, allowed: bool, danger| {
            item(
                palette,
                title,
                data,
                allowed.then(|| Message::ProfileAction(name.to_owned(), action)),
                danger,
            )
        };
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
        .spacing(ITEM_SPACING)
        .width(164)
    };
    popup::panel(
        palette,
        graphics::operation_icon(navigation::ELLIPSIS, ICON_SIZE, None),
        8,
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
    let confirm = button::view(palette, check, button::Tone::Text)
        .padding(6)
        .on_press_maybe(can_submit.then_some(Message::SubmitProfileName));
    let cancel = button::view(
        palette,
        graphics::operation_icon(action::X, ICON_SIZE, palette.danger),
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
#[path = "../../../../tests/src/ui/pages/catalog/menu_test.rs"]
mod tests;
