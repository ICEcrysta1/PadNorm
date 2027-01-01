//! 界面语言、主题、字体与字号选择。

use iced_controls::Element;
use iced_controls::layout::select_row;
use iced_controls::style::system_font_families;
use padnorm_core::plugins::PluginItemRef;
use padnorm_core::settings::Language;
use padnorm_i18n::message;
use padnorm_theme::FONT_SIZE_RANGE;

use super::super::Message;
use super::super::Page;
use super::layout::matches;
use super::layout::rows;
use crate::ui::app::theme;
use crate::ui::app::theme::Palette;
use crate::ui::workspace::localized_text;

#[derive(Clone, PartialEq)]
struct ThemeChoice {
    selection: Option<PluginItemRef>,
    name: String,
}

pub(super) fn view<'a>(
    palette: Palette,
    page: &'a Page,
    query: &str,
) -> Option<Element<'a, Message>> {
    let mut items = Vec::new();
    let title = message::settings_interface_language();
    let hint = message::settings_interface_language_hint();
    if matches(query, &[title, hint]) {
        items.push(select_row(
            palette,
            title,
            hint,
            Language::ALL,
            Some(page.draft.language),
            Some(Message::Language),
            ToString::to_string,
        ));
    }

    let title = message::settings_interface_theme();
    let hint = message::settings_interface_theme_hint();
    if matches(query, &[title, hint]) {
        let mut themes = vec![ThemeChoice {
            selection: None,
            name: message::settings_default_theme().to_owned(),
        }];
        let available = page.registry.iter().flat_map(|registry| registry.themes());
        themes.extend(available.map(|(manifest, item)| ThemeChoice {
            selection: Some(PluginItemRef {
                plugin: manifest.guid.clone(),
                id: item.id.clone(),
            }),
            name: localized_text(&item.name, manifest.default_language.as_deref()).to_owned(),
        }));
        // 默认主题固定在首位，其余主题按当前显示名称排序，忽略大小写。
        themes[1..].sort_by_cached_key(|theme| theme.name.to_lowercase());
        let selected_theme = themes
            .iter()
            .find(|theme| theme.selection == page.draft.theme)
            .cloned();
        items.push(select_row(
            palette,
            title,
            hint,
            &themes,
            selected_theme,
            Some(|theme: ThemeChoice| Message::Theme(theme.selection)),
            |theme| theme.name.clone(),
        ));
    }

    let title = message::settings_interface_font();
    let hint = message::settings_interface_font_hint();
    if matches(query, &[title, hint]) {
        let families = system_font_families().iter().map(String::as_str);
        let fonts: Vec<_> = std::iter::once(None).chain(families.map(Some)).collect();
        let selected = page
            .draft
            .font
            .as_deref()
            .and_then(theme::installed_font_family);
        items.push(select_row(
            palette,
            title,
            hint,
            &fonts,
            Some(selected),
            Some(|font: Option<&str>| Message::Font(font.map(str::to_owned))),
            |font| {
                font.unwrap_or_else(message::settings_follow_theme)
                    .to_owned()
            },
        ));
    }
    let sizes: Vec<_> = FONT_SIZE_RANGE.collect();
    for (title, hint, selected, change) in [
        (
            message::settings_text_size(),
            message::settings_text_size_hint(),
            page.draft.font_sizes.text,
            Message::TextSize as fn(u8) -> Message,
        ),
        (
            message::settings_caption_size(),
            message::settings_caption_size_hint(),
            page.draft.font_sizes.caption,
            Message::CaptionSize,
        ),
    ] {
        if matches(query, &[title, hint]) {
            items.push(select_row(
                palette,
                title,
                hint,
                &sizes,
                Some(selected),
                Some(change),
                |size| format!("{size} px"),
            ));
        }
    }
    rows(items)
}
