//! 本地插件库的筛选、排序和条目。

use std::cmp::Reverse;

use iced_controls::Element;
use iced_controls::button;
use iced_controls::graphics::operation_icon;
use iced_controls::layout as control_layout;
use iced_controls::layout::Column;
use iced_controls::layout::Fill;
use iced_controls::layout::column;
use iced_controls::layout::container;
use iced_controls::layout::row;
use iced_controls::layout::space;
use iced_controls::segmented;
use iced_controls::style::Border;
use iced_controls::style::Font;
use iced_controls::style::font;
use iced_controls::text as control_text;
use iced_controls::toggle;
use padnorm_i18n::display::detail;
use padnorm_i18n::display::version;
use padnorm_i18n::message;

use super::super::Message;
use super::super::Page;
use super::super::state::Filter;
use super::super::state::SortOrder;
use super::components::matches_search;
use super::components::search_input;
use super::components::sort_menu;
use crate::assets::navigation;
use crate::plugins::PluginEntry;
use crate::plugins::PluginSource;
use crate::plugins::localized_text;
use crate::plugins::runtime::PluginPhase;
use crate::ui::theme;
use crate::ui::theme::Palette;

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
        let status = iced_controls::layout::responsive(move |size| {
            let search = search_input(
                palette,
                &self.local_search,
                size.width,
                Message::LocalSearch,
            );
            let title = row![
                operation_icon(navigation::PLUGIN.as_bytes(), 14, palette.curve),
                control_text::label(palette, message::plugin_local_library())
                    .color(palette.text_bright),
            ]
            .spacing(9)
            .align_y(iced_controls::layout::Center);
            let state = control_text::caption(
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
                    row![title, space().width(Fill), state]
                        .spacing(10)
                        .align_y(iced_controls::layout::Center),
                    search,
                ]
                .spacing(10)
                .into()
            } else {
                row![title, search, space().width(Fill), state]
                    .spacing(10)
                    .align_y(iced_controls::layout::Center)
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
        .height(iced_controls::layout::Shrink);
        let filters = row![
            segmented::view(
                palette,
                &[Filter::All, Filter::Enabled, Filter::Disabled],
                |filter| filter == self.filter,
                |filter| Some(Message::Filter(filter)),
                segmented::Appearance::Tabs
            )
            .width(237),
            space().width(Fill),
            sort_menu(palette, self.sort, Message::Sort)
        ]
        .spacing(12)
        .align_y(iced_controls::layout::Center);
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
                container(control_text::caption(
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
                .padding(iced_controls::layout::Padding {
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
                    .push(control_layout::divider(palette));
            }
            list = list.push(rows);
        }
        if entries.is_empty() {
            list = list.push(control_text::caption(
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
            control_text::label(palette, entry.name().into_owned())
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
            description = description.push(control_text::caption(palette, text));
        }
        if !entry.is_registered() {
            description = description.push(
                control_text::caption(palette, message::plugin_load_failed())
                    .color(palette.danger_text),
            );
        } else if manifest
            .is_some_and(|item| matches!(self.phases.get(&item.guid), Some(PluginPhase::Failed)))
        {
            description = description.push(
                control_text::caption(palette, message::plugin_runtime_failed())
                    .color(palette.danger_text),
            );
        }
        let select = button::view(
            palette,
            row![self.logo(palette, entry, 40), description]
                .spacing(12)
                .align_y(iced_controls::layout::Center),
            button::Tone::ListEntry,
        )
        .width(Fill)
        .on_press(Message::Select(entry.directory.clone()));
        let version = manifest
            .filter(|item| !item.version.is_empty())
            .map(|item| version(&item.version))
            .unwrap_or_default();
        let toggle = toggle::view(
            palette,
            self.enabled(entry),
            manifest
                .filter(|_| entry.is_registered())
                .map(|manifest| Message::Toggle(manifest.guid.clone(), !self.enabled(entry))),
        );
        container(
            row![
                select,
                row![
                    control_text::caption(palette, version)
                        .color(palette.text_tertiary)
                        .width(Fill),
                    iced_controls::interaction::lock_input(self.operation.running(), toggle),
                ]
                .width(100)
                .spacing(14)
                .align_y(iced_controls::layout::Center),
            ]
            .spacing(14)
            .align_y(iced_controls::layout::Center),
        )
        .padding(12)
        .style(move |_| container::Style {
            background: selected.then_some(palette.navigation_background.into()),
            ..container::Style::default()
        })
        .into()
    }
}
