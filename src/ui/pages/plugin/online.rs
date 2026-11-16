//! 在线插件库的搜索、分组、版本状态与详情；仓库状态仍由设置页持有。

use super::*;
use iced::widget::column;
use repository::{Catalog, Plugin, Source};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy)]
enum Entry<'a> {
    Available(&'a Source, &'a Plugin),
    Installed(&'a PluginEntry),
}

impl<'a> Entry<'a> {
    fn guid(self) -> Option<&'a str> {
        match self {
            Self::Available(_, plugin) => Some(&plugin.guid),
            Self::Installed(entry) => entry
                .manifest
                .as_ref()
                .map(|manifest| manifest.guid.as_str()),
        }
    }

    fn name(self) -> std::borrow::Cow<'a, str> {
        match self {
            Self::Available(_, plugin) => std::borrow::Cow::Borrowed(localized_text(
                &plugin.name,
                plugin.default_language.as_deref(),
            )),
            Self::Installed(entry) => entry.name(),
        }
    }

    fn matches(self, query: &str) -> bool {
        let id = match self {
            Self::Available(_, plugin) => Some(plugin.id.as_str()),
            Self::Installed(entry) => entry.manifest.as_ref().map(|manifest| manifest.id.as_str()),
        };
        query.is_empty()
            || self.name().to_lowercase().contains(query)
            || id.is_some_and(|id| id.to_lowercase().contains(query))
    }
}

impl Page {
    pub(super) fn installed(&self, guid: &str) -> Option<&PluginEntry> {
        self.registry.entries().iter().find(|entry| {
            entry.source == PluginSource::Online
                && entry
                    .manifest
                    .as_ref()
                    .is_some_and(|manifest| manifest.guid == guid)
        })
    }

    pub(super) fn has_update(&self, plugin: &Plugin) -> bool {
        self.installed(&plugin.guid)
            .and_then(|entry| entry.manifest.as_ref())
            .is_some_and(|manifest| newer(&plugin.version, &manifest.version))
    }

    pub(super) fn online_view<'a>(
        &'a self,
        catalog: &'a Catalog,
        refreshing: bool,
    ) -> Element<'a, Message> {
        let mut plugins: Vec<_> = catalog
            .indexes
            .iter()
            .filter(|index| index.source.enabled)
            .flat_map(|index| {
                index
                    .plugins
                    .iter()
                    .map(|plugin| Entry::Available(&index.source, plugin))
            })
            .collect();
        for entry in self
            .registry
            .entries()
            .iter()
            .filter(|entry| entry.source == PluginSource::Online)
        {
            if !plugins.iter().any(|item| {
                item.guid().is_some()
                    && item.guid()
                        == entry
                            .manifest
                            .as_ref()
                            .map(|manifest| manifest.guid.as_str())
            }) {
                plugins.push(Entry::Installed(entry));
            }
        }
        plugins.sort_by(|a, b| {
            self.registry
                .last_used(b.guid().unwrap_or_default())
                .cmp(&self.registry.last_used(a.guid().unwrap_or_default()))
                .then_with(|| a.name().cmp(&b.name()))
        });
        let enabled = |item: Entry<'_>| match item {
            Entry::Available(_, plugin) => self
                .installed(&plugin.guid)
                .is_some_and(|entry| self.enabled(entry)),
            Entry::Installed(entry) => self.enabled(entry),
        };
        let has_update =
            |item| matches!(item, Entry::Available(_, plugin) if self.has_update(plugin));
        let enabled_count = plugins
            .iter()
            .filter(|item| enabled(**item))
            .filter_map(|item| item.guid())
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        let updates = plugins
            .iter()
            .filter(|item| has_update(**item))
            .filter_map(|item| item.guid())
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        let last_check = catalog
            .indexes
            .iter()
            .filter(|index| index.source.enabled)
            .filter_map(|index| index.fetched_at)
            .max();
        let elapsed = last_check.map(|time| {
            let age = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs()
                .saturating_sub(time);
            match age {
                0..60 => i18n!(just_now).to_owned(),
                60..3600 => i18n!(minutes_ago, age / 60),
                3600..86400 => i18n!(hours_ago, age / 3600),
                _ => i18n!(days_ago, age / 86400),
            }
        });
        let status = iced::widget::responsive(move |size| {
            let search = controls::input(i18n!(search_plugins), &self.search)
                .width(if size.width < 850.0 {
                    (size.width - 24.0).min(384.0)
                } else {
                    384.0
                })
                .size(12)
                .line_height(Pixels(17.0))
                .padding([6.5, 12.0])
                .on_input(Message::Search)
                .style(|theme, status| {
                    let mut style = controls::input_style(theme, status);
                    style.background = crate::ui::theme::panel().into();
                    style.placeholder = crate::ui::theme::text_tertiary();
                    style
                });
            let title = row![
                operation_icon(
                    include_bytes!("../../assets/plugin.svg"),
                    14,
                    theme::curve()
                ),
                controls::label(i18n!(online_plugins)).color(theme::text_bright())
            ]
            .spacing(9)
            .align_y(iced::Center);
            let checked = controls::caption(if refreshing {
                i18n!(checking).to_owned()
            } else {
                elapsed.as_ref().map_or_else(
                    || i18n!(unchecked).into(),
                    |age| i18n!(last_check, age = age),
                )
            });
            let state = controls::caption(i18n!(
                online_plugin_counts,
                enabled_count = enabled_count,
                updates = updates
            ))
            .color(theme::success_outline());
            let inner: Element<'_, Message> = if size.width < 850.0 {
                column![
                    row![title, Space::new().width(Fill), state]
                        .spacing(10)
                        .align_y(iced::Center),
                    row![search, Space::new().width(Fill), checked]
                        .spacing(10)
                        .align_y(iced::Center)
                ]
                .spacing(10)
                .into()
            } else {
                row![title, search, Space::new().width(Fill), checked, state]
                    .spacing(10)
                    .align_y(iced::Center)
                    .into()
            };
            container(inner)
                .padding(12)
                .style(|_| container::Style {
                    background: Some(theme::control().into()),
                    border: Border {
                        radius: 6.0.into(),
                        ..Border::default()
                    },
                    ..container::Style::default()
                })
                .into()
        });
        let total = plugins.len();
        let filters = iced::widget::responsive(move |size| {
            let tabs = controls::segmented(
                &[
                    Filter::All,
                    Filter::Enabled,
                    Filter::Disabled,
                    Filter::Updates,
                ],
                |filter| filter == self.online_filter,
                |filter| Some(Message::OnlineFilter(filter)),
                controls::SegmentedAppearance::Tabs,
            )
            .width(315);
            let sort = row![
                operation_icon(
                    include_bytes!("../../assets/arrow-down-wide-narrow.svg"),
                    13,
                    theme::text()
                ),
                controls::caption(i18n!(plugin_count_recent, total))
            ]
            .spacing(6)
            .align_y(iced::Center);
            if size.width < 650.0 {
                column![tabs, container(sort).align_right(Fill)]
                    .spacing(12)
                    .into()
            } else {
                row![tabs, Space::new().width(Fill), sort]
                    .spacing(12)
                    .align_y(iced::Center)
                    .into()
            }
        });
        let mut content = column![status, filters].spacing(16).width(Fill);
        for index in catalog.indexes.iter().filter(|index| index.source.enabled) {
            if let Some(error) = &index.error {
                content = content.push(
                    row![
                        operation_icon(
                            include_bytes!("../../assets/circle-x.svg"),
                            13,
                            theme::danger()
                        ),
                        controls::caption(format!("{}：{error}", index.source.url))
                            .color(theme::danger())
                            .width(Fill)
                    ]
                    .spacing(7)
                    .align_y(iced::Center),
                );
            }
        }
        let query = self.search.trim().to_lowercase();
        plugins.retain(|item| {
            item.matches(&query)
                && match self.online_filter {
                    Filter::All => true,
                    Filter::Enabled => enabled(*item),
                    Filter::Disabled => !enabled(*item),
                    Filter::Updates => has_update(*item),
                }
        });
        let empty = plugins.is_empty();
        let mut groups = Column::new().spacing(20).width(Fill);
        for is_enabled in [true, false] {
            let group: Vec<_> = plugins
                .iter()
                .copied()
                .filter(|item| enabled(*item) == is_enabled)
                .collect();
            if group.is_empty() {
                continue;
            }
            let mut rows = column![
                container(controls::caption(format!(
                    "{} · {}",
                    if is_enabled {
                        i18n!(filter_enabled)
                    } else {
                        i18n!(filter_disabled)
                    },
                    group.len()
                )))
                .padding(iced::Padding {
                    top: 0.0,
                    right: 12.0,
                    bottom: 12.0,
                    left: 12.0
                })
            ]
            .width(Fill);
            for item in group {
                rows = rows.push(controls::divider()).push(match item {
                    Entry::Available(source, plugin) => self.online_entry(source, plugin),
                    Entry::Installed(entry) => self.entry(entry),
                });
            }
            groups = groups.push(rows.push(controls::divider()));
        }
        if empty {
            groups = groups.push(controls::caption(if refreshing {
                i18n!(loading_online)
            } else if query.is_empty() && self.online_filter == Filter::All {
                i18n!(no_online_plugins)
            } else {
                i18n!(no_matching_plugins)
            }));
        }
        content.push(groups).into()
    }

    fn online_entry<'a>(&'a self, source: &'a Source, plugin: &'a Plugin) -> Element<'a, Message> {
        let installed = self.installed(&plugin.guid);
        let enabled = installed.is_some_and(|entry| self.enabled(entry));
        let selected = self
            .online_selected
            .as_ref()
            .is_some_and(|(url, guid)| url == &source.url && guid == &plugin.guid)
            || (self.online_selected.is_none()
                && installed.is_some_and(|entry| self.selected.as_ref() == Some(&entry.directory)));
        let icon = if let Some(entry) = installed {
            self.logo(entry, 18)
        } else {
            operation_icon(
                include_bytes!("../../assets/plugin.svg"),
                18,
                theme::curve(),
            )
            .into()
        };
        let icon = container(icon).center(40).style(|_| container::Style {
            background: Some(theme::control_hover().into()),
            border: Border {
                radius: 6.0.into(),
                ..Border::default()
            },
            ..container::Style::default()
        });
        let icon: Element<'_, Message> = if self.has_update(plugin) {
            iced::widget::stack![
                icon,
                container(
                    container(Space::new().width(6).height(6)).style(|_| container::Style {
                        background: Some(theme::warning().into()),
                        border: Border {
                            radius: 3.0.into(),
                            ..Border::default()
                        },
                        ..container::Style::default()
                    })
                )
                .padding(6)
                .align_x(iced::Right)
                .width(40)
                .height(40)
                .style(|_| container::Style::default())
            ]
            .into()
        } else {
            icon.into()
        };
        let select = button(
            row![
                icon,
                column![
                    controls::label(localized_text(
                        &plugin.name,
                        plugin.default_language.as_deref()
                    ))
                    .font(Font {
                        weight: font::Weight::Medium,
                        ..theme::FONT
                    })
                    .color(if installed.is_none() || enabled {
                        theme::text_primary()
                    } else {
                        theme::text()
                    }),
                    controls::caption(localized_text(
                        &plugin.description,
                        plugin.default_language.as_deref()
                    ))
                ]
                .spacing(3)
                .width(Fill)
            ]
            .spacing(12)
            .align_y(iced::Center),
        )
        .width(Fill)
        .padding(0)
        .on_press(Message::SelectOnline(
            source.url.clone(),
            plugin.guid.clone(),
        ))
        .style(|_, _| button::Style {
            text_color: theme::text_primary(),
            ..button::Style::default()
        });
        let action: Element<'_, Message> = if let Some(entry) = installed {
            controls::toggle(
                enabled,
                (!self.busy && entry.is_registered())
                    .then(|| Message::Toggle(plugin.guid.clone(), !enabled)),
            )
        } else {
            controls::button(
                container(operation_icon(
                    include_bytes!("../../assets/download.svg"),
                    14,
                    theme::curve(),
                ))
                .center(30),
                controls::ButtonTone::Standard,
            )
            .width(30)
            .height(30)
            .padding(0)
            .on_press_maybe((!self.busy).then(|| Message::Download(plugin.clone())))
            .into()
        };
        container(
            row![
                select,
                row![
                    controls::caption(format!(
                        "v{}",
                        installed
                            .and_then(|entry| entry.manifest.as_ref())
                            .map_or(plugin.version.as_str(), |item| item.version.as_str())
                    ))
                    .color(theme::text_tertiary())
                    .width(Fill),
                    action,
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
            background: selected.then_some(theme::navigation_background().into()),
            ..container::Style::default()
        })
        .into()
    }

    pub(super) fn online_properties<'a>(
        &'a self,
        source: &'a Source,
        plugin: &'a Plugin,
    ) -> Element<'a, Message> {
        let content = column![
            row![
                controls::label(i18n!(plugin_details))
                    .color(theme::text_bright())
                    .width(Fill),
                operation_icon(include_bytes!("../../assets/info.svg"), 15, theme::text())
            ]
            .spacing(8)
            .align_y(iced::Center),
            controls::selection_summary(
                operation_icon(
                    include_bytes!("../../assets/plugin.svg"),
                    20,
                    theme::curve()
                )
                .into(),
                localized_text(&plugin.name, plugin.default_language.as_deref()),
                format!("ID · {}", plugin.id),
                6.0
            ),
            controls::divider(),
            column![
                controls::label(i18n!(integration)).color(theme::text()),
                detail_row(
                    i18n!(source),
                    if source.is_official() {
                        i18n!(official)
                    } else {
                        i18n!(third_party)
                    }
                    .to_owned()
                ),
                detail_row(
                    i18n!(author),
                    if plugin.author.is_empty() {
                        i18n!(unspecified)
                    } else {
                        &plugin.author
                    }
                    .to_owned()
                ),
                guid_row(&plugin.guid)
            ]
            .spacing(10),
            controls::divider(),
            controls::caption(localized_text(
                &plugin.description,
                plugin.default_language.as_deref()
            )),
        ]
        .spacing(14)
        .width(Fill);
        let footer = controls::button(
            container(
                row![
                    operation_icon(
                        include_bytes!("../../assets/download.svg"),
                        14,
                        theme::success_foreground()
                    ),
                    controls::label(i18n!(install_plugin)).color_maybe(None::<iced::Color>)
                ]
                .spacing(8)
                .align_y(iced::Center),
            )
            .center_x(Fill),
            controls::ButtonTone::Success,
        )
        .width(Fill)
        .height(40)
        .padding([10, 0])
        .on_press_maybe((!self.busy).then(|| Message::Download(plugin.clone())));
        controls::property_panel(content, footer)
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
mod tests {
    use super::newer;

    #[test]
    fn updates_compare_numeric_versions_without_offering_downgrades() {
        assert!(newer("0.10.0", "0.9.0"));
        assert!(!newer("0.9.0", "0.10.0"));
        assert!(!newer("0.1", "0.1.0"));
        assert!(!newer("0.1.0", "0.1.0"));
        assert!(!newer("preview", "0.1.0"));
    }
}
