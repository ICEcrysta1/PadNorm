//! 界面语言、主题与字体选择。

use iced_controls::Element;
use iced_controls::layout::container;
use iced_controls::select;
use iced_controls::style::system_font_families;
use padnorm_core::plugins::PluginItemRef;
use padnorm_core::plugins::Registry;
use padnorm_core::settings::Language;
use padnorm_i18n::message;

use super::super::Message;
use super::super::Page;
use super::layout::matches;
use super::layout::rows;
use crate::ui::app::theme;
use crate::ui::app::theme::Palette;
use crate::ui::workspace::setting_row;

#[derive(Clone, PartialEq)]
struct ThemeChoice {
    selection: Option<PluginItemRef>,
    name: String,
}

impl std::fmt::Display for ThemeChoice {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.name)
    }
}

pub(super) fn view<'a>(
    palette: Palette,
    page: &'a Page,
    registry: &Registry,
    query: &str,
) -> Option<Element<'a, Message>> {
    let mut items = Vec::new();
    let title = message::settings_interface_language();
    let hint = message::settings_interface_language_hint();
    if matches(query, &[title, hint]) {
        let language = select::view(
            palette,
            Language::ALL,
            Some(page.draft.language),
            Some(Message::Language),
            ToString::to_string,
        );
        items.push(setting_row(
            palette,
            title,
            hint,
            container(language).width(200),
        ));
    }

    let title = message::settings_interface_theme();
    let hint = message::settings_interface_theme_hint();
    if matches(query, &[title, hint]) {
        let mut themes = vec![ThemeChoice {
            selection: None,
            name: message::settings_default_theme().to_owned(),
        }];
        themes.extend(registry.themes().map(|(manifest, item)| {
            ThemeChoice {
                selection: Some(PluginItemRef {
                    plugin: manifest.guid.clone(),
                    id: item.id.clone(),
                }),
                name: crate::ui::app::localized_text(
                    &item.name,
                    manifest.default_language.as_deref(),
                )
                .to_owned(),
            }
        }));
        // 默认主题固定在首位，其余主题按当前显示名称排序，忽略大小写。
        themes[1..].sort_by_cached_key(|theme| theme.name.to_lowercase());
        let selected_theme = themes
            .iter()
            .find(|theme| theme.selection == page.draft.theme)
            .cloned();
        let theme = select::view(
            palette,
            &themes,
            selected_theme,
            Some(|theme: ThemeChoice| Message::Theme(theme.selection)),
            ToString::to_string,
        );
        items.push(setting_row(
            palette,
            title,
            hint,
            container(theme).width(200),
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
        let font = select::view(
            palette,
            &fonts,
            Some(selected),
            Some(|font: Option<&str>| Message::Font(font.map(str::to_owned))),
            |font| {
                font.unwrap_or_else(message::settings_follow_theme)
                    .to_owned()
            },
        );
        items.push(setting_row(
            palette,
            title,
            hint,
            container(font).width(200),
        ));
    }
    rows(items)
}
