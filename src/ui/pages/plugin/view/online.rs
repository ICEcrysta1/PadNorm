//! 在线插件库的搜索、分组、版本状态与详情；仓库状态仍由设置页持有。

use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::time::Duration;
use std::time::UNIX_EPOCH;

use iced_controls::Element;
use iced_controls::button;
use iced_controls::graphics::operation_icon;
use iced_controls::layout as control_layout;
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
use padnorm_i18n::display::plugin_id;
use padnorm_i18n::display::version;
use padnorm_i18n::message;

use super::super::Message;
use super::super::Page;
use super::super::state::Filter;
use super::super::state::SortOrder;
use super::components::matches_search;
use super::components::plugin_logo;
use super::components::search_input;
use super::components::sort_menu;
use super::properties::capabilities;
use super::properties::integration;
use super::properties::online_source_name;
use crate::assets::action;
use crate::assets::navigation;
use crate::assets::status;
use crate::plugins::PluginEntry;
use crate::plugins::PluginSource;
use crate::plugins::localized_text;
use crate::plugins::repository::Catalog;
use crate::plugins::repository::Plugin;
use crate::plugins::repository::Source;
use crate::ui::theme;
use crate::ui::theme::Palette;

struct Entry<'a> {
    guid: Option<&'a str>,
    id: Option<&'a str>,
    name: std::borrow::Cow<'a, str>,
    online: Option<(&'a Source, &'a Plugin)>,
    installed: Option<&'a PluginEntry>,
    enabled: bool,
    has_update: bool,
}

impl Entry<'_> {
    fn updated_at(&self) -> Option<Duration> {
        if let Some((_, plugin)) = self.online {
            if let Some(seconds) = plugin.listing.updated_at {
                return Some(Duration::from_secs(seconds));
            }
            // 仅当本机清单与索引同版时，才使用它的修改时间。
            if self.installed?.manifest.as_ref()?.version != plugin.release().version {
                return None;
            }
        }
        self.installed?.updated_at?.duration_since(UNIX_EPOCH).ok()
    }
}

impl Page {
    pub(super) fn has_update(plugin: &Plugin, installed: Option<&PluginEntry>) -> bool {
        installed
            .and_then(|entry| entry.manifest.as_ref())
            .is_some_and(|manifest| newer(&plugin.release().version, &manifest.version))
    }

    pub(super) fn online_view<'a>(
        &'a self,
        palette: Palette,
        catalog: &'a Catalog,
        refreshing: bool,
    ) -> Element<'a, Message> {
        let mut plugins: Vec<_> = catalog
            .indexes
            .iter()
            .filter(|index| index.source.enabled)
            .flat_map(|index| {
                index.plugins.iter().map(|plugin| {
                    let listing = &plugin.listing;
                    let guid = &listing.release.guid;
                    let installed = self.installed(guid);
                    Entry {
                        guid: Some(guid),
                        id: Some(&listing.id),
                        name: localized_text(&listing.name, listing.default_language.as_deref())
                            .into(),
                        online: Some((&index.source, plugin)),
                        installed,
                        enabled: installed.is_some_and(|entry| self.enabled(entry)),
                        has_update: Self::has_update(plugin, installed),
                    }
                })
            })
            .collect();
        let mut listed: BTreeSet<_> = plugins.iter().filter_map(|item| item.guid).collect();
        plugins.extend(
            self.registry()
                .entries()
                .iter()
                .filter(|entry| entry.source == PluginSource::Online)
                .filter_map(|entry| {
                    let guid = entry
                        .manifest
                        .as_ref()
                        .map(|manifest| manifest.guid.as_str());
                    guid.is_none_or(|guid| listed.insert(guid)).then(|| Entry {
                        guid,
                        id: entry.manifest.as_ref().map(|manifest| manifest.id.as_str()),
                        name: entry.name(),
                        online: None,
                        installed: Some(entry),
                        enabled: self.enabled(entry),
                        has_update: false,
                    })
                }),
        );
        let enabled_count = plugins
            .iter()
            .filter(|item| item.enabled)
            .filter_map(|item| item.guid)
            .collect::<BTreeSet<_>>()
            .len();
        let updates = plugins
            .iter()
            .filter(|item| item.has_update)
            .filter_map(|item| item.guid)
            .collect::<BTreeSet<_>>()
            .len();
        let last_check = catalog
            .indexes
            .iter()
            .filter(|index| index.source.enabled)
            .filter_map(|index| index.fetched_at)
            .max();
        let elapsed = last_check.map(|timestamp| {
            padnorm_i18n::display::elapsed(
                crate::plugins::repository::unix_seconds().saturating_sub(timestamp),
            )
        });
        let status = iced_controls::layout::responsive(move |size| {
            let search = search_input(palette, &self.search, size.width, Message::Search);
            let title = row![
                operation_icon(navigation::PLUGIN.as_bytes(), 14, palette.curve),
                control_text::label(palette, message::plugin_online_library())
                    .color(palette.text_bright)
            ]
            .spacing(9)
            .align_y(iced_controls::layout::Center);
            let checked = control_text::caption(
                palette,
                if refreshing {
                    message::plugin_checking().to_owned()
                } else {
                    elapsed.as_ref().map_or_else(
                        || message::plugin_unchecked().into(),
                        |age| message::plugin_last_check(&age),
                    )
                },
            );
            let state = control_text::caption(
                palette,
                message::plugin_online_counts(&enabled_count, &updates),
            )
            .color(palette.success_outline);
            let inner: Element<'_, Message> = if size.width < 850.0 {
                column![
                    row![title, space().width(Fill), state]
                        .spacing(10)
                        .align_y(iced_controls::layout::Center),
                    row![search, space().width(Fill), checked]
                        .spacing(10)
                        .align_y(iced_controls::layout::Center)
                ]
                .spacing(10)
                .into()
            } else {
                row![title, search, space().width(Fill), checked, state]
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
        let filters = iced_controls::layout::responsive(move |size| {
            let tabs = segmented::view(
                palette,
                &[
                    Filter::All,
                    Filter::Enabled,
                    Filter::Disabled,
                    Filter::Updates,
                ],
                |filter| filter == self.online_filter,
                |filter| Some(Message::OnlineFilter(filter)),
                segmented::Appearance::Tabs,
            )
            .width(315);
            let sort = sort_menu(palette, self.online_sort, Message::OnlineSort);
            if size.width < 650.0 {
                column![tabs, container(sort).align_right(Fill)]
                    .spacing(12)
                    .into()
            } else {
                row![tabs, space().width(Fill), sort]
                    .spacing(12)
                    .align_y(iced_controls::layout::Center)
                    .into()
            }
        })
        .height(iced_controls::layout::Shrink);
        // 仓库抓取错误经 messages 原生弹窗投递，列表不再内联错误块。
        let content = column![status, filters].spacing(16).width(Fill);
        let query = self.search.trim().to_lowercase();
        plugins.retain(|item| {
            matches_search(&item.name, item.id, &query)
                && match self.online_filter {
                    Filter::All => true,
                    Filter::Enabled => item.enabled,
                    Filter::Disabled => !item.enabled,
                    Filter::Updates => item.has_update,
                }
        });
        match self.online_sort {
            SortOrder::Name => plugins.sort_by_cached_key(|item| item.name.to_lowercase()),
            SortOrder::Time => plugins
                .sort_by_cached_key(|item| (Reverse(item.updated_at()), item.name.to_lowercase())),
            SortOrder::Recent => plugins.sort_by(|a, b| {
                self.registry()
                    .last_used(b.guid.unwrap_or_default())
                    .cmp(&self.registry().last_used(a.guid.unwrap_or_default()))
                    .then_with(|| a.name.cmp(&b.name))
            }),
        }
        let empty = plugins.is_empty();
        let mut groups = column![].spacing(20).width(Fill);
        for is_enabled in [true, false] {
            let group: Vec<_> = plugins
                .iter()
                .filter(|item| item.enabled == is_enabled)
                .collect();
            if group.is_empty() {
                continue;
            }
            let mut rows = column![
                container(control_text::caption(
                    palette,
                    detail(
                        if is_enabled {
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
            for item in group {
                let row = if let Some((source, plugin)) = item.online {
                    self.online_entry(palette, source, plugin, item)
                } else if let Some(installed) = item.installed {
                    self.entry(palette, installed)
                } else {
                    continue;
                };
                rows = rows.push(row).push(control_layout::divider(palette));
            }
            groups = groups.push(rows);
        }
        if empty && !refreshing {
            groups = groups.push(control_text::caption(
                palette,
                if query.is_empty() && self.online_filter == Filter::All {
                    message::plugin_online_empty()
                } else {
                    message::plugin_no_matches()
                },
            ));
        }
        content.push(groups).into()
    }

    fn online_entry<'a>(
        &'a self,
        palette: Palette,
        source: &'a Source,
        plugin: &'a Plugin,
        item: &Entry<'a>,
    ) -> Element<'a, Message> {
        let installed = item.installed;
        let enabled = item.enabled;
        let release = plugin.release();
        let selected = self
            .online_selected
            .as_ref()
            .is_some_and(|(url, guid)| url == &source.url && guid == &release.guid)
            || (self.online_selected.is_none()
                && installed.is_some_and(|entry| self.selected.as_ref() == Some(&entry.directory)));
        let icon = if let Some(entry) = installed {
            self.logo(palette, entry, 40)
        } else {
            plugin_logo(self.online_logos.get(release), 40, palette.curve)
        };
        let icon: Element<'_, Message> = if item.has_update {
            iced_controls::layout::stack![
                icon,
                container(container(space().width(6).height(6)).style(move |_| {
                    container::Style {
                        background: Some(palette.warning.into()),
                        border: Border {
                            radius: 3.0.into(),
                            ..Border::default()
                        },
                        ..container::Style::default()
                    }
                }))
                .padding(6)
                .align_x(iced_controls::layout::Right)
                .width(40)
                .height(40)
                .style(move |_| container::Style::default())
            ]
            .into()
        } else {
            icon
        };
        let select = button::view(
            palette,
            row![
                icon,
                column![
                    control_text::label(palette, item.name.clone())
                        .font(Font {
                            weight: font::Weight::Medium,
                            ..theme::FONT
                        })
                        .color(if installed.is_none() || enabled {
                            palette.text_primary
                        } else {
                            palette.text
                        }),
                    control_text::caption(
                        palette,
                        localized_text(
                            &plugin.listing.description,
                            plugin.listing.default_language.as_deref()
                        )
                    )
                ]
                .spacing(3)
                .width(Fill)
            ]
            .spacing(12)
            .align_y(iced_controls::layout::Center),
            button::Tone::ListEntry,
        )
        .width(Fill)
        .on_press(Message::SelectOnline(
            source.url.clone(),
            release.guid.clone(),
        ));
        let action: Element<'_, Message> = if let Some(entry) = installed {
            toggle::view(
                palette,
                enabled,
                entry
                    .is_registered()
                    .then(|| Message::Toggle(release.guid.clone(), !enabled)),
            )
        } else {
            button::view(
                palette,
                container(operation_icon(action::DOWNLOAD, 14, palette.curve)).center(30),
                button::Tone::Standard,
            )
            .width(30)
            .height(30)
            .padding(0)
            .on_press_with(move || Message::Download(Box::new(plugin.clone())))
            .into()
        };
        container(
            row![
                select,
                row![
                    control_text::caption(
                        palette,
                        version(
                            installed
                                .and_then(|entry| entry.manifest.as_ref())
                                .map_or(release.version.as_str(), |item| item.version.as_str())
                        )
                    )
                    .color(palette.text_tertiary)
                    .width(Fill),
                    iced_controls::interaction::lock_input(self.operation.running(), action),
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

    pub(super) fn online_properties<'a>(
        &'a self,
        palette: Palette,
        source: &'a Source,
        plugin: &'a Plugin,
    ) -> Element<'a, Message> {
        let content = column![
            row![
                control_text::label(palette, message::plugin_details())
                    .color(palette.text_bright)
                    .width(Fill),
                operation_icon(status::INFO, 15, palette.text)
            ]
            .spacing(8)
            .align_y(iced_controls::layout::Center),
            control_layout::selection_summary(
                palette,
                plugin_logo(self.online_logos.get(plugin.release()), 42, palette.curve),
                localized_text(
                    &plugin.listing.name,
                    plugin.listing.default_language.as_deref()
                ),
                Some(plugin_id(&plugin.listing.id)),
            ),
            control_layout::divider(palette),
            integration(
                palette,
                online_source_name(source),
                &plugin.release().guid,
                [&plugin.listing.author, ""],
                [
                    &plugin.listing.license,
                    plugin.manifest().map_or("", |item| item.license.as_str()),
                ],
            ),
            control_layout::divider(palette),
            if plugin.is_preview_pending() {
                column![
                    control_text::label(palette, message::plugin_capabilities())
                        .color(palette.text),
                    control_text::caption(palette, message::ui_reading())
                ]
                .spacing(10)
                .into()
            } else {
                capabilities(palette, plugin.manifest())
            },
        ]
        .spacing(14)
        .width(Fill);
        // 预览抓取错误经 messages 原生弹窗投递，详情不再内联错误文本。
        let footer = button::view(
            palette,
            container(
                row![
                    operation_icon(action::DOWNLOAD, 14, palette.success_foreground),
                    control_text::label(palette, message::plugin_install())
                        .color_maybe(None::<iced_controls::style::Color>)
                ]
                .spacing(8)
                .align_y(iced_controls::layout::Center),
            )
            .center_x(Fill),
            button::Tone::Success,
        )
        .width(Fill)
        .height(40)
        .padding([10, 0])
        .on_press_with(move || Message::Download(Box::new(plugin.clone())));
        control_layout::property_panel(
            palette,
            content,
            iced_controls::interaction::lock_input(self.operation.running(), footer),
        )
    }
}

// 当前插件使用点分数字版本；无法比较的展示版本不触发更新，更不自动降级。
fn newer(candidate: &str, installed: &str) -> bool {
    let parse = |version: &str| {
        version
            .trim_start_matches('v')
            .split('.')
            .map(str::parse::<u64>)
            .collect::<Result<Vec<_>, _>>()
            .ok()
    };
    match (parse(candidate), parse(installed)) {
        (Some(mut candidate), Some(mut installed)) => {
            let length = candidate.len().max(installed.len());
            candidate.resize(length, 0);
            installed.resize(length, 0);
            candidate > installed
        }
        _ => false,
    }
}

#[cfg(test)]
#[path = "../../../../../tests/src/ui/pages/plugin/view/online_test.rs"]
mod tests;
