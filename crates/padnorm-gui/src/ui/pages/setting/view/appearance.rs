//! 界面语言、主题与字体选择。

use iced_controls::Element;
use iced_controls::layout as control_layout;
use iced_controls::layout::Padding;
use iced_controls::layout::column;
use iced_controls::layout::container;
use iced_controls::select;
use iced_controls::style::system_font_families;
use iced_controls::text as control_text;
use padnorm_core::plugins::PluginItemRef;
use padnorm_core::plugins::Registry;
use padnorm_core::settings::Language;
use padnorm_i18n::message;

use super::super::Message;
use super::setting_row;
use crate::ui::theme;
use crate::ui::theme::Palette;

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
    registry: &Registry,
    language: Language,
    selected_theme: Option<&'a PluginItemRef>,
    selected_font: Option<&str>,
) -> Element<'a, Message> {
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
            name: crate::ui::display::localized_text(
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
        .find(|theme| theme.selection.as_ref() == selected_theme)
        .cloned();
    let families = system_font_families().iter().map(String::as_str);
    let fonts: Vec<_> = std::iter::once(None).chain(families.map(Some)).collect();
    let selected_font = selected_font.and_then(theme::installed_font_family);
    column![
        container(control_text::caption(palette, message::settings_other())).padding(Padding {
            bottom: 10.0,
            ..Padding::ZERO
        }),
        selection_row(
            palette,
            message::settings_interface_language(),
            message::settings_interface_language_hint(),
            select::view(
                palette,
                Language::ALL,
                Some(language),
                Some(Message::Language),
                ToString::to_string,
                7,
                (theme::CAPTION_SIZE, 16.0),
            ),
        ),
        control_layout::divider(palette),
        selection_row(
            palette,
            message::settings_interface_theme(),
            message::settings_interface_theme_hint(),
            select::view(
                palette,
                &themes,
                selected_theme,
                Some(|theme: ThemeChoice| Message::Theme(theme.selection)),
                ToString::to_string,
                7,
                (theme::CAPTION_SIZE, 16.0),
            ),
        ),
        control_layout::divider(palette),
        selection_row(
            palette,
            message::settings_interface_font(),
            message::settings_interface_font_hint(),
            select::view(
                palette,
                &fonts,
                Some(selected_font),
                Some(|font: Option<&str>| Message::Font(font.map(str::to_owned))),
                |font| font
                    .unwrap_or_else(message::settings_follow_theme)
                    .to_owned(),
                7,
                (theme::CAPTION_SIZE, 16.0),
            ),
        ),
        control_layout::divider(palette),
    ]
    .into()
}

fn selection_row<'a>(
    palette: Palette,
    title: &'static str,
    hint: &'static str,
    picker: Element<'a, Message>,
) -> Element<'a, Message> {
    setting_row(palette, title, hint, container(picker).width(200))
}
