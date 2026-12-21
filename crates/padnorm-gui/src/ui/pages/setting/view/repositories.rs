//! 在线仓库列表、添加入口与来源状态。

use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use iced_controls::Element;
use iced_controls::button;
use iced_controls::graphics::operation_icon;
use iced_controls::input;
use iced_controls::layout::Center;
use iced_controls::layout::Fill;
use iced_controls::layout::Shrink;
use iced_controls::layout::container;
use iced_controls::layout::row;
use iced_controls::style::Border;
use iced_controls::text::caption;
use iced_controls::text::label;
use iced_controls::toggle;
use padnorm_core::plugins::repository::Catalog;
use padnorm_core::plugins::repository::Source;
use padnorm_i18n::message;

use super::super::Message;
use super::super::Page;
use super::layout::matches;
use super::layout::remove_button;
use super::layout::rows;
use crate::assets::action;
use crate::assets::status;
use crate::ui::app::theme::ICON_SIZE;
use crate::ui::app::theme::Palette;
use crate::ui::app::theme::SECTION_SPACING;
use crate::ui::workspace::PROPERTY_INDENT;
use crate::ui::workspace::action_button;
use crate::ui::workspace::setting_row;

pub(super) fn view<'a>(
    palette: Palette,
    page: &'a Page,
    catalog: &Catalog,
    refreshing: bool,
    query: &str,
) -> Option<Element<'a, Message>> {
    let saved = page.sources().list();
    let mut items = Vec::new();
    for source in page.draft.sources.list() {
        let name = if source.is_official() {
            message::plugin_official_repository().to_owned()
        } else {
            source
                .host()
                .unwrap_or_else(|| message::plugin_third_party_repository().into())
        };
        if matches(query, &[&name, &source.url]) {
            let applied = saved.contains(&source);
            items.push(source_row(
                palette, page, catalog, refreshing, applied, source, name,
            ));
        }
    }
    let title = message::settings_add_repository();
    let hint = message::settings_repository_address_hint();
    if matches(query, &[title, hint]) {
        let input = input::view(
            palette,
            "https://example.com/online_repo.yaml",
            &page.address,
            |input| {
                input
                    .width(300)
                    .on_input(Message::Address)
                    .on_submit(Message::Add)
            },
        );
        let add = action_button(
            palette,
            action::PLUS,
            message::ui_add(),
            button::Tone::Success,
            Shrink,
        )
        .on_press(Message::Add);
        items.push(setting_row(
            palette,
            title,
            hint,
            row![input, add].spacing(SECTION_SPACING).align_y(Center),
        ));
    }
    if !items.is_empty() {
        let warning = caption(palette, message::settings_repository_warning())
            .width(Fill)
            .color(palette.warning_text);
        items.insert(0, container(warning).padding(PROPERTY_INDENT).into());
    }
    rows(items)
}

fn source_row(
    palette: Palette,
    page: &Page,
    catalog: &Catalog,
    refreshing: bool,
    applied: bool,
    source: Source,
    name: String,
) -> Element<'static, Message> {
    let official = source.is_official();
    let index = catalog.indexes.iter().find(|index| index.source == source);
    let detail = if !applied {
        message::settings_pending_apply().to_owned()
    } else if !source.enabled {
        message::plugin_disabled().to_owned()
    } else if let Some(index) = index {
        if index.error.is_some() {
            if index.fetched_at.is_some() {
                message::plugin_previous_count(&(index.plugins.len()))
            } else {
                message::plugin_fetch_failed().to_owned()
            }
        } else if official {
            message::plugin_count(&(index.plugins.len()))
        } else {
            let age = elapsed_since(index.fetched_at.unwrap_or_default());
            message::plugin_index_updated(&age)
        }
    } else if refreshing {
        message::ui_reading().to_owned()
    } else {
        message::ui_unread().to_owned()
    };
    let actions: Element<'_, Message> = if official {
        container(
            row![
                operation_icon(status::SHIELD_CHECK, ICON_SIZE, palette.text_bright),
                label(palette, message::ui_official()).color(palette.text_bright),
            ]
            .spacing(8)
            .align_y(Center),
        )
        .padding(8)
        .style(move |_| container::Style {
            background: Some(palette.control.into()),
            border: Border::default().rounded(palette.radii.control),
            ..container::Style::default()
        })
        .into()
    } else {
        row![
            toggle::view(
                palette,
                source.enabled,
                Some(Message::Toggle(source.url.clone(), !source.enabled))
            ),
            remove_button(palette, page, Message::Remove(source.url.clone())),
        ]
        .spacing(SECTION_SPACING)
        .align_y(Center)
        .into()
    };
    setting_row(
        palette,
        name,
        padnorm_i18n::display::detail(&source.url, detail),
        actions,
    )
}

/// 距上次抓取的显示时长，系统时间回拨时按零处理。
fn elapsed_since(timestamp: u64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    padnorm_i18n::display::elapsed(now.saturating_sub(timestamp))
}
