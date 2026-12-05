//! 界面语言、配色与字体选择。

use iced_controls::Element;
use iced_controls::layout as control_layout;
use iced_controls::layout::Fill;
use iced_controls::layout::Padding;
use iced_controls::layout::Pixels;
use iced_controls::layout::column;
use iced_controls::layout::container;
use iced_controls::layout::row;
use iced_controls::select;
use iced_controls::style::system_font_families;
use iced_controls::text as control_text;
use padnorm_core::plugins::Registry;
use padnorm_core::settings::Language;
use padnorm_i18n::message;
use padnorm_plugin_api::ControlId;

use super::super::Message;
use crate::ui::theme;
use crate::ui::theme::Palette;

#[derive(Clone, PartialEq)]
struct ThemeChoice {
    selection: Option<ControlId>,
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
    selected_theme: Option<&'a ControlId>,
    selected_font: Option<&str>,
) -> Element<'a, Message> {
    let mut themes = vec![ThemeChoice {
        selection: None,
        name: message::settings_default_theme().to_owned(),
    }];
    themes.extend(registry.themes().map(|(manifest, item)| {
        ThemeChoice {
            selection: Some(ControlId {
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
    // 默认配色固定在首位，其余配色按当前显示名称排序，忽略大小写。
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
            message::settings_color_theme(),
            message::settings_color_theme_hint(),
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
                    .unwrap_or_else(message::settings_default_font)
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
    container(
        row![
            column![
                control_text::label(palette, title).line_height(Pixels(19.0)),
                control_text::caption(palette, hint).line_height(Pixels(16.0)),
            ]
            .spacing(3)
            .width(Fill),
            container(picker).width(200),
        ]
        .spacing(12)
        .align_y(iced_controls::layout::Center),
    )
    .padding(12)
    .into()
}
