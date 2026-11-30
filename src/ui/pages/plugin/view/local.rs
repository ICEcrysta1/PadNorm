//! 本地插件库的筛选、排序和条目。

use crate::assets::navigation;
use crate::i18n::display::detail;
use crate::i18n::display::version;
use crate::i18n::localized_text;
use crate::i18n::message;
use crate::plugins::PluginEntry;
use crate::plugins::PluginSource;
use crate::plugins::runtime::PluginPhase;
use crate::ui::controls;
use crate::ui::controls::operation_icon;
use crate::ui::theme::Palette;
use crate::ui::theme::{self};
use iced::Border;
use iced::Element;
use iced::Fill;
use iced::Font;
use iced::font;
use iced::widget::Column;
use iced::widget::Space;
use iced::widget::column;
use iced::widget::container;
use iced::widget::row;
use std::cmp::Reverse;

use super::super::Message;
use super::super::Page;
use super::super::state::Filter;
use super::super::state::SortOrder;
use super::components::matches_search;
use super::components::search_input;
use super::components::sort_menu;

impl Page {
    pub(super) fn local_view(
        &self,
        palette: Palette,
    ) -> (Element<'_, Message>, Column<'_, Message>) {
        let mut entries: Vec<_> = self
            .registry()
            .entries()
            .iter()
            .filter(|entry| entry.source == PluginSource::Offline)
            .collect();
        let library_empty = entries.is_empty();
        let count = entries.iter().filter(|entry| self.enabled(entry)).count();
        let status = iced::widget::responsive(move |size| {
            let search = search_input(
                palette,
                &self.local_search,
                size.width,
                Message::LocalSearch,
            );
            let title = row![
                operation_icon(navigation::PLUGIN.as_bytes(), 14, palette.curve),
                controls::label(palette, message::plugin_local_library())
                    .color(palette.text_bright),
            ]
            .spacing(9)
            .align_y(iced::Center);
            let state = controls::caption(
                palette,
                if self.operation.running() {
                    message::ui_working().to_owned()
                } else {
                    message::plugin_enabled_count(&count)
                },
            )
            .color(palette.success_outline);
            let inner: Element<'_, Message> = if size.width < 850.0 {
                column![
                    row![title, Space::new().width(Fill), state]
                        .spacing(10)
                        .align_y(iced::Center),
                    search,
                ]
                .spacing(10)
                .into()
            } else {
                row![title, search, Space::new().width(Fill), state]
                    .spacing(10)
                    .align_y(iced::Center)
                    .into()
            };
            container(inner)
                .padding(12)
                .style(move |_| container::Style {
                    background: Some(palette.control.into()),
                    border: Border {
                        radius: 6.0.into(),
                        ..Border::default()
                    },
                    ..container::Style::default()
                })
                .into()
        })
        .height(iced::Shrink);
        let filters = row![
            controls::segmented(
                palette,
                &[Filter::All, Filter::Enabled, Filter::Disabled],
                |filter| filter == self.filter,
                |filter| Some(Message::Filter(filter)),
                controls::SegmentedAppearance::Tabs
            )
            .width(237),
            Space::new().width(Fill),
            sort_menu(palette, self.sort, Message::Sort)
        ]
        .spacing(12)
        .align_y(iced::Center);
        let query = self.local_search.trim().to_lowercase();
        entries.retain(|entry| {
            matches_search(
                &entry.name(),
                entry.manifest.as_ref().map(|manifest| manifest.id.as_str()),
                &query,
            ) && match self.filter {
                Filter::Enabled => self.enabled(entry),
                Filter::Disabled => !self.enabled(entry),
                _ => true,
            }
        });
        match self.sort {
            SortOrder::Name => entries.sort_by_cached_key(|entry| entry.name().to_lowercase()),
            SortOrder::Time => entries.sort_by_cached_key(|entry| {
                (Reverse(entry.updated_at), entry.name().to_lowercase())
            }),
            SortOrder::Recent => entries.sort_by(|a, b| {
                let used = |entry: &PluginEntry| {
                    entry
                        .manifest
                        .as_ref()
                        .map_or(0, |item| self.registry().last_used(&item.guid))
                };
                used(b)
                    .cmp(&used(a))
                    .then_with(|| a.directory.cmp(&b.directory))
            }),
        }
        let mut list = Column::new().spacing(20).width(Fill);
        for enabled in [true, false] {
            let group: Vec<_> = entries
                .iter()
                .copied()
                .filter(|entry| self.enabled(entry) == enabled)
                .collect();
            if group.is_empty() {
                continue;
            }
            let mut rows = column![
                container(controls::caption(
                    palette,
                    detail(
                        if enabled {
                            message::plugin_filter_enabled()
                        } else {
                            message::plugin_filter_disabled()
                        },
                        group.len()
                    )
                ))
                .padding(iced::Padding {
                    top: 0.0,
                    right: 12.0,
                    bottom: 12.0,
                    left: 12.0
                })
            ]
            .width(Fill);
            for entry in group {
                rows = rows
                    .push(self.entry(palette, entry))
                    .push(controls::divider(palette));
            }
            list = list.push(rows);
        }
        if entries.is_empty() {
            list = list.push(controls::caption(
                palette,
                if !query.is_empty() {
                    message::plugin_no_matches()
                } else if library_empty {
                    message::plugin_local_empty()
                } else if self.filter == Filter::Enabled {
                    message::plugin_enabled_empty()
                } else {
                    message::plugin_disabled_empty()
                },
            ));
        }
        (column![status, filters].spacing(16).into(), list)
    }

    pub(super) fn entry<'a>(
        &'a self,
        palette: Palette,
        entry: &'a PluginEntry,
    ) -> Element<'a, Message> {
        let selected =
            self.online_selected.is_none() && self.selected.as_ref() == Some(&entry.directory);
        let manifest = entry.manifest.as_deref();
        let mut description = column![
            controls::label(palette, entry.name().into_owned())
                .font(Font {
                    weight: font::Weight::Medium,
                    ..theme::FONT
                })
                .color(if self.enabled(entry) {
                    palette.text_primary
                } else {
                    palette.text
                })
        ]
        .spacing(3)
        .width(Fill);
        if let Some(text) = manifest
            .map(|item| localized_text(&item.description, item.default_language.as_deref()))
            .filter(|text| !text.is_empty())
        {
            description = description.push(controls::caption(palette, text));
        }
        if !entry.is_registered() {
            description = description.push(
                controls::caption(palette, message::plugin_load_failed())
                    .color(palette.danger_text),
            );
        } else if manifest
            .is_some_and(|item| matches!(self.phases.get(&item.guid), Some(PluginPhase::Failed)))
        {
            description = description.push(
                controls::caption(palette, message::plugin_runtime_failed())
                    .color(palette.danger_text),
            );
        }
        let select = controls::button(
            palette,
            row![self.logo(palette, entry, 40), description]
                .spacing(12)
                .align_y(iced::Center),
            controls::ButtonTone::ListEntry,
        )
        .width(Fill)
        .on_press(Message::Select(entry.directory.clone()));
        let version = manifest
            .filter(|item| !item.version.is_empty())
            .map(|item| version(&item.version))
            .unwrap_or_default();
        let toggle = controls::toggle(
            palette,
            self.enabled(entry),
            entry.is_registered().then(|| {
                Message::Toggle(
                    manifest.expect("有效声明").guid.clone(),
                    !self.enabled(entry),
                )
            }),
        );
        container(
            row![
                select,
                row![
                    controls::caption(palette, version)
                        .color(palette.text_tertiary)
                        .width(Fill),
                    controls::lock_input(self.operation.running(), toggle),
                ]
                .width(100)
                .spacing(14)
                .align_y(iced::Center),
            ]
            .spacing(14)
            .align_y(iced::Center),
        )
        .padding(12)
        .style(move |_| container::Style {
            background: selected.then_some(palette.navigation_background.into()),
            ..container::Style::default()
        })
        .into()
    }
}
