//! 界面语言与配色选择。

use iced::Element;
use iced::Fill;
use iced::Padding;
use iced::Pixels;
use iced::widget::column;
use iced::widget::container;
use iced::widget::row;
use padnorm_plugin_api::ControlId;

use crate::i18n::message;
use crate::plugins::Registry;
use crate::settings::Language;
use crate::ui::controls;
use crate::ui::theme;
use crate::ui::theme::Palette;

use super::super::Message;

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
) -> Element<'a, Message> {
    let mut themes = vec![ThemeChoice {
        selection: None,
        name: message::settings_default_theme().to_owned(),
    }];
    themes.extend(
        registry.themes().map(|(manifest, item)| ThemeChoice {
            selection: Some(ControlId {
                plugin: manifest.guid.clone(),
                id: item.id.clone(),
            }),
            name: crate::i18n::localized_text(&item.name, manifest.default_language.as_deref())
                .to_owned(),
        }),
    );
    // 默认配色固定在首位，其余配色按当前显示名称排序，忽略大小写。
    themes[1..].sort_by_cached_key(|theme| theme.name.to_lowercase());
    let selected_theme = themes
        .iter()
        .find(|theme| theme.selection.as_ref() == selected_theme)
        .cloned();
    column![
        container(controls::caption(palette, message::settings_other())).padding(Padding {
            bottom: 10.0,
            ..Padding::ZERO
        }),
        container(
            row![
                column![
                    controls::label(palette, message::settings_interface_language())
                        .line_height(Pixels(19.0)),
                    controls::caption(palette, message::settings_interface_language_hint())
                        .line_height(Pixels(16.0)),
                ]
                .spacing(3)
                .width(Fill),
                container(controls::select(
                    palette,
                    Language::ALL,
                    Some(language),
                    Some(Message::Language),
                    ToString::to_string,
                    7,
                    (theme::CAPTION_SIZE, 16.0),
                ))
                .width(200),
            ]
            .spacing(12)
            .align_y(iced::Center),
        )
        .padding(12),
        controls::divider(palette),
        container(
            row![
                column![
                    controls::label(palette, message::settings_color_theme())
                        .line_height(Pixels(19.0)),
                    controls::caption(palette, message::settings_color_theme_hint())
                        .line_height(Pixels(16.0)),
                ]
                .spacing(3)
                .width(Fill),
                container(controls::select(
                    palette,
                    &themes,
                    selected_theme,
                    Some(|theme: ThemeChoice| Message::Theme(theme.selection)),
                    ToString::to_string,
                    7,
                    (theme::CAPTION_SIZE, 16.0),
                ))
                .width(200),
            ]
            .spacing(12)
            .align_y(iced::Center),
        )
        .padding(12),
        controls::divider(palette),
    ]
    .into()
}
