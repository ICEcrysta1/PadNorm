//! 持久映射选项与已记忆的设备。

use iced_controls::Element;
use iced_controls::layout::container;
use iced_controls::layout::property_row;
use iced_controls::layout::setting_row;
use iced_controls::text::caption;
use iced_controls::text::label;
use iced_controls::toggle;
use padnorm_i18n::message;

use super::super::Message;
use super::super::Page;
use super::layout::matches;
use super::layout::remove_button;
use super::layout::rows;
use crate::ui::app::theme::Palette;
use crate::ui::workspace::PROPERTY_INDENT;

pub(super) fn view<'a>(
    palette: Palette,
    page: &'a Page,
    query: &str,
) -> Option<Element<'a, Message>> {
    let mut items = Vec::new();
    let title = message::settings_restore_mapping();
    let hint = message::settings_restore_mapping_hint();
    if matches(query, &[title, hint]) {
        let enabled = page.draft.restore_mapping;
        items.push(setting_row(
            palette,
            title,
            hint,
            toggle::view(palette, enabled, Some(Message::RestoreMapping(!enabled))),
        ));
    }
    for (id, name) in &page.draft.mappings {
        let name = if name.is_empty() {
            message::settings_remembered_controller()
        } else {
            name.as_str()
        };
        if matches(query, &[name]) {
            items.push(property_row(
                palette,
                label(palette, name).color(palette.text_bright),
                None,
                remove_button(palette, page, Message::RemoveMapping(id.clone())),
            ));
        }
    }
    if page.draft.mappings.is_empty() && query.is_empty() {
        items.push(
            container(caption(palette, message::settings_no_remembered_devices()))
                .padding(PROPERTY_INDENT)
                .into(),
        );
    }
    rows(items)
}
