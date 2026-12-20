//! 将清单和本地目录合并为两个分组，搜索、状态筛选与排序使用同一套规则。

use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::time::Duration;
use std::time::UNIX_EPOCH;

use iced_controls::Element;
use iced_controls::layout::Fill;
use iced_controls::layout::SectionAction;
use iced_controls::layout::collapsible;
use iced_controls::layout::column;
use iced_controls::layout::container;
use iced_controls::layout::list_panel;
use iced_controls::render::image;
use iced_controls::style::Style;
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
use super::super::state::SortOrder;
use crate::assets::action;
use crate::ui::app::theme::ITEM_SPACING;
use crate::ui::app::theme::Palette;
use crate::ui::workspace::compact_action;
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

pub(super) struct Entry<'a> {
    pub(super) origin: Origin<'a>,
    pub(super) logo: Option<&'a image::Handle>,
    pub(super) name: Cow<'a, str>,
    pub(super) description: &'a str,
    pub(super) version: Option<&'a str>,
    pub(super) enabled: bool,
    pub(super) has_update: bool,
    id: Option<&'a str>,
    guid: Option<&'a str>,
}

impl Entry<'_> {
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

    fn downloadable(&self) -> bool {
        self.has_update || self.origin.installed().is_none()
    }
}

pub(super) struct Library<'a> {
    local: Vec<Entry<'a>>,
    online: Vec<Entry<'a>>,
    pub(super) downloadable: usize,
}

impl Page {
    pub(super) fn has_update(plugin: &Plugin, installed: Option<&PluginEntry>) -> bool {
        installed
            .and_then(|entry| entry.manifest.as_ref())
            .is_some_and(|manifest| plugin.release().is_newer_than(&manifest.version))
    }

    pub(super) fn library<'a>(
        &'a self,
        catalog: &'a Catalog,
        online_logos: &'a BTreeMap<Release, image::Handle>,
    ) -> Library<'a> {
        let language = padnorm_i18n::language();
        let directory = |entry: &'a PluginEntry| {
            let manifest = entry.manifest.as_deref();
            Entry {
                origin: Origin::Directory(entry),
                logo: self.logos.get(&entry.directory),
                name: plugin_name(entry, language),
                description: manifest.map_or("", |item| {
                    localized_text(&item.description, item.default_language.as_deref())
                }),
                version: manifest.map(|item| item.version.as_str()),
                enabled: self.registry().entry_enabled(entry),
                has_update: false,
                id: manifest.map(|item| item.id.as_str()),
                guid: manifest.map(|item| item.guid.as_str()),
            }
        };
        let mut local: Vec<_> = self
            .registry()
            .entries()
            .iter()
            .filter(|entry| entry.source == PluginSource::Offline)
            .map(directory)
            .collect();
        let mut online = Vec::new();
        let mut listed = BTreeSet::new();
        for index in catalog.indexes.iter().filter(|index| index.source.enabled) {
            for plugin in &index.plugins {
                let listing = plugin.listing();
                let release = plugin.release();
                let installed = self.installed_online(&release.guid);
                if let Some(entry) = installed {
                    listed.insert(entry.directory.as_path());
                }
                online.push(Entry {
                    origin: Origin::Online(&index.source, plugin, installed),
                    logo: installed
                        .and_then(|entry| self.logos.get(&entry.directory))
                        .or_else(|| online_logos.get(release)),
                    name: localized_text(&listing.name, listing.default_language.as_deref()).into(),
                    description: localized_text(
                        &listing.description,
                        listing.default_language.as_deref(),
                    ),
                    version: Some(
                        installed
                            .and_then(|entry| entry.manifest.as_ref())
                            .map_or(release.version.as_str(), |item| item.version.as_str()),
                    ),
                    enabled: installed.is_some_and(|entry| self.registry().entry_enabled(entry)),
                    has_update: Self::has_update(plugin, installed),
                    id: Some(&listing.id),
                    guid: Some(&release.guid),
                });
            }
        }
        online.extend(self.unlisted_online_entries(listed).map(directory));
        let downloadable = online
            .iter()
            .filter(|item| item.downloadable())
            .filter_map(|item| item.guid)
            .collect::<BTreeSet<_>>()
            .len();
        let query = self.search.trim().to_lowercase();
        for entries in [&mut local, &mut online] {
            entries.retain(|item| {
                let matches = query.is_empty()
                    || item.name.to_lowercase().contains(&query)
                    || item.id.is_some_and(|id| id.to_lowercase().contains(&query));
                matches
                    && match self.filter {
                        Filter::All => true,
                        Filter::Downloadable => item.downloadable(),
                        Filter::Enabled => item.enabled,
                        Filter::Disabled => item.origin.installed().is_some() && !item.enabled,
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
        Library {
            local,
            online,
            downloadable,
        }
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
                    action::DOWNLOAD,
                    (!self.operation.running()).then(|| on_message(Message::InstallLocal)),
                ),
                PluginSource::Online => (action::REFRESH_CW, refresh.cloned()),
            };
            collapsible(
                section_style(palette),
                title,
                self.sections.get(&source),
                on_message(Message::ToggleGroup(source)),
                Some(SectionAction::Inline(compact_action(
                    palette, icon, on_press,
                ))),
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
                &library.local,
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
        .spacing(Style::from(palette).dimensions.list_spacing)
        .width(Fill);
        list_panel(palette, Some(self.filters(palette).map(on_message)), groups)
    }
}
