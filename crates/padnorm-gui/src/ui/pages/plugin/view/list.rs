//! 已安装目录与在线仓库分别展示，搜索、状态筛选与排序使用同一套规则。

use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::time::Duration;
use std::time::UNIX_EPOCH;

use iced_controls::Element;
use iced_controls::button;
use iced_controls::layout::Fill;
use iced_controls::layout::Padding;
use iced_controls::layout::collapsible;
use iced_controls::layout::column;
use iced_controls::layout::container;
use iced_controls::layout::list_panel;
use iced_controls::render::image;
use iced_controls::text::caption;
use padnorm_core::plugins::PluginEntry;
use padnorm_core::plugins::PluginSource;
use padnorm_core::plugins::repository::Catalog;
use padnorm_core::plugins::repository::Plugin;
use padnorm_core::plugins::repository::Release;
use padnorm_core::plugins::repository::Source;
use padnorm_i18n::message;

use super::super::Message;
use super::super::Page;
use super::super::state::Filter;
use super::super::state::Selection;
use super::super::state::SortOrder;
use crate::assets::action;
use crate::ui::app::theme::ITEM_SPACING;
use crate::ui::app::theme::Palette;
use crate::ui::app::theme::SECTION_SPACING;
use crate::ui::workspace::localized_text;
use crate::ui::workspace::plugin_name;
use crate::ui::workspace::section_style;

#[derive(Clone, Copy)]
pub(super) enum Origin<'a> {
    Directory(&'a PluginEntry),
    Online(&'a Source, &'a Plugin, Option<&'a PluginEntry>),
}

impl<'a> Origin<'a> {
    pub(super) fn installed(self) -> Option<&'a PluginEntry> {
        match self {
            Self::Directory(entry) => Some(entry),
            Self::Online(_, _, entry) => entry,
        }
    }
}

#[derive(Clone)]
pub(super) struct Entry<'a> {
    pub(super) origin: Origin<'a>,
    pub(super) logo: Option<&'a image::Handle>,
    pub(super) name: Cow<'a, str>,
    pub(super) description: &'a str,
    pub(super) version: Option<&'a str>,
    pub(super) enabled: bool,
    pub(super) has_update: bool,
    pub(super) id: Option<&'a str>,
    guid: Option<&'a str>,
}

impl Entry<'_> {
    pub(super) fn selection(&self) -> Selection {
        match self.origin {
            Origin::Online(source, plugin, _) => Selection::Online {
                source: source.url.clone(),
                guid: plugin.release().guid.clone(),
            },
            Origin::Directory(entry) => Selection::Directory(entry.directory.clone()),
        }
    }

    fn updated_at(&self) -> Option<Duration> {
        if let Origin::Online(_, plugin, _) = self.origin {
            if let Some(seconds) = plugin.listing().updated_at {
                return Some(Duration::from_secs(seconds));
            }
            // 只有索引与本地清单同版，才可借用本地修改时间。
            if self.version? != plugin.release().version {
                return None;
            }
        }
        self.origin
            .installed()?
            .updated_at()?
            .duration_since(UNIX_EPOCH)
            .ok()
    }

    pub(super) fn disabled(&self) -> bool {
        self.origin.installed().is_some() && !self.enabled
    }

    fn downloadable(&self) -> bool {
        self.has_update || self.origin.installed().is_none()
    }
}

pub(super) struct Library<'a> {
    installed: Vec<Entry<'a>>,
    online: Vec<Entry<'a>>,
}

impl Page {
    pub(super) fn is_selected(&self, item: &Entry<'_>) -> bool {
        match (&self.selected, item.origin) {
            (Some(Selection::Directory(path)), Origin::Directory(entry)) => {
                path == &entry.directory
            }
            (Some(Selection::Online { source, guid }), Origin::Online(index, plugin, _)) => {
                source == &index.url && guid == &plugin.release().guid
            }
            _ => false,
        }
    }

    pub(super) fn library<'a>(
        &'a self,
        catalog: &'a Catalog,
        online_logos: &'a BTreeMap<Release, image::Handle>,
    ) -> (Library<'a>, Option<Entry<'a>>) {
        let mut online = Vec::new();
        let mut by_directory = BTreeMap::new();
        for index in catalog.indexes.iter().filter(|index| index.source.enabled) {
            for plugin in &index.plugins {
                let listing = plugin.listing();
                let release = plugin.release();
                let installed = self.installed_online(&release.guid);
                if let Some(entry) = installed {
                    // 只为仓库实际对应的目录提供更新，避免同 GUID 的失败副本误用。
                    by_directory.entry(&entry.directory).or_insert(online.len());
                }
                let installed_version = installed
                    .and_then(|entry| entry.manifest.as_ref())
                    .map(|manifest| manifest.version.as_str());
                online.push(Entry {
                    origin: Origin::Online(&index.source, plugin, installed),
                    logo: installed
                        .and_then(|entry| self.local.logos.get(&entry.directory))
                        .or_else(|| online_logos.get(release)),
                    name: localized_text(&listing.name, listing.default_language.as_deref()).into(),
                    description: localized_text(
                        &listing.description,
                        listing.default_language.as_deref(),
                    ),
                    version: Some(installed_version.unwrap_or(&release.version)),
                    enabled: installed.is_some_and(|entry| self.registry().entry_enabled(entry)),
                    has_update: installed_version
                        .is_some_and(|version| release.is_newer_than(version)),
                    id: Some(&listing.id),
                    guid: Some(&release.guid),
                });
            }
        }
        // 筛选前解析详情。仓库停用或下架后，已安装项仍按目录管理。
        let mut selected = online.iter().find(|item| self.is_selected(item)).cloned();
        let selected_path = self.selected_entry().map(|entry| &entry.directory);
        let language = padnorm_i18n::language();
        let mut installed = Vec::new();
        for entry in self.registry().entries() {
            let manifest = entry.manifest.as_deref();
            let listing = by_directory.get(&entry.directory).map(|&i| &online[i]);
            let item = Entry {
                origin: Origin::Directory(entry),
                logo: self
                    .local
                    .logos
                    .get(&entry.directory)
                    .or_else(|| listing?.logo),
                name: plugin_name(entry, language),
                description: manifest.map_or("", |item| {
                    localized_text(&item.description, item.default_language.as_deref())
                }),
                version: manifest.map(|item| item.version.as_str()),
                enabled: self.registry().entry_enabled(entry),
                has_update: listing.is_some_and(|item| item.has_update),
                id: manifest.map(|item| item.id.as_str()),
                guid: manifest.map(|item| item.guid.as_str()),
            };
            if selected.is_none() && selected_path == Some(&entry.directory) {
                selected = Some(Entry {
                    origin: listing.map_or(item.origin, |item| item.origin),
                    ..item.clone()
                });
            }
            installed.push(item);
        }
        let query = self.search.trim().to_lowercase();
        for entries in [&mut installed, &mut online] {
            entries.retain(|item| {
                let matches = query.is_empty()
                    || item.name.to_lowercase().contains(&query)
                    || item.id.is_some_and(|id| id.to_lowercase().contains(&query));
                matches
                    && match self.filter {
                        Filter::All => true,
                        Filter::Downloadable => item.downloadable(),
                        Filter::Enabled => item.enabled,
                        Filter::Disabled => item.disabled(),
                    }
            });
            match self.sort {
                SortOrder::Name => entries.sort_by_cached_key(|item| item.name.to_lowercase()),
                SortOrder::Time => entries.sort_by_cached_key(|item| {
                    (Reverse(item.updated_at()), item.name.to_lowercase())
                }),
                SortOrder::Recent => entries.sort_by_cached_key(|item| {
                    (
                        Reverse(self.registry().last_used(item.guid.unwrap_or_default())),
                        item.name.to_lowercase(),
                    )
                }),
            }
        }
        (Library { installed, online }, selected)
    }

    pub(super) fn list<'a, M: Clone + 'a>(
        &'a self,
        palette: Palette,
        library: &Library<'a>,
        refresh: Option<&M>,
        on_message: fn(Message) -> M,
    ) -> Element<'a, M> {
        let section = |source, title, entries: &[Entry<'a>], empty| {
            let (icon, on_press) = match source {
                PluginSource::Offline => (
                    action::HARD_DRIVE_DOWNLOAD,
                    (!self.operation.running()).then(|| on_message(Message::InstallLocal)),
                ),
                PluginSource::Online => (action::REFRESH_CW, refresh.cloned()),
            };
            collapsible(
                section_style(palette),
                title,
                self.sections.get(&source),
                on_message(Message::ToggleGroup(source)),
                Some(button::icon(palette, icon).on_press_maybe(on_press).into()),
                || {
                    if entries.is_empty() {
                        let hint = if self.filter == Filter::All && self.search.trim().is_empty() {
                            empty
                        } else {
                            message::ui_no_results()
                        };
                        return container(caption(palette, hint)).padding(8).into();
                    }
                    let items: Element<'_, Message> =
                        column(entries.iter().map(|item| self.entry(palette, item)))
                            .spacing(ITEM_SPACING)
                            .into();
                    items.map(on_message)
                },
            )
        };
        let groups = column![
            section(
                PluginSource::Offline,
                message::plugin_local_library(),
                &library.installed,
                message::plugin_local_empty()
            ),
            section(
                PluginSource::Online,
                message::plugin_online_library(),
                &library.online,
                if refresh.is_none() {
                    message::plugin_refreshing()
                } else {
                    message::plugin_online_empty()
                }
            ),
        ]
        .spacing(SECTION_SPACING)
        .padding(Padding::ZERO.top(ITEM_SPACING))
        .width(Fill);
        list_panel(palette, Some(self.filters(palette).map(on_message)), groups)
    }
}
