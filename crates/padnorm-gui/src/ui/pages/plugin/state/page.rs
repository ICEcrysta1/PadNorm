//! 插件页状态、注册快照与后台操作。

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc;

use iced_controls::render::image;
use iced_controls::runtime::Task;
use padnorm_core::files::background::Background;
use padnorm_core::integrations::output::Category;
use padnorm_core::integrations::output::Output;
use padnorm_core::mapping::gamepad::Command;
use padnorm_core::plugins;
use padnorm_core::plugins::Diagnostic;
use padnorm_core::plugins::PluginEntry;
use padnorm_core::plugins::PluginPhase;
use padnorm_core::plugins::PluginSource;
use padnorm_core::plugins::Registry;
use padnorm_core::plugins::repository;
use padnorm_platform::wait::Wake;
use padnorm_plugin_api::ConfigControl;
use padnorm_plugin_api::ConfigForm;

use super::Filter;
use super::Message;
use super::SortOrder;
use super::images::IconCache;
use super::images::LocalIcons;
use crate::ui::app::dialog;
use crate::ui::app::task::Operation;
use crate::ui::app::task::background_task;
use crate::ui::workspace::History;
use crate::ui::workspace::plugin_form::ButtonIcons;

pub(in crate::ui) type OnlineLogos = BTreeMap<repository::Release, image::Handle>;

type Configurations = BTreeMap<PathBuf, ConfigForm>;

#[derive(Clone)]
pub(in crate::ui) struct Page {
    output: Output,
    registry: Arc<Registry>,
    pending_registry: Option<Arc<Registry>>,
    commands: mpsc::Sender<Command>,
    wake: Wake,
    pub(in crate::ui::pages::plugin) selected: Option<PathBuf>,
    pub(in crate::ui::pages::plugin) filter: Filter,
    pub(in crate::ui::pages::plugin) sort: SortOrder,
    pub(in crate::ui::pages::plugin) collapsed: BTreeSet<PluginSource>,
    pub(in crate::ui::pages::plugin) phases: BTreeMap<String, PluginPhase>,
    pub(in crate::ui::pages::plugin) diagnostics: Vec<Diagnostic>,
    pub(in crate::ui::pages::plugin) operation: Operation,
    pub(in crate::ui::pages::plugin) logos: BTreeMap<PathBuf, image::Handle>,
    pub(in crate::ui) button_icons: ButtonIcons,
    icon_cache: Arc<IconCache>,
    icon_diagnostics: BTreeMap<PathBuf, Vec<Diagnostic>>,
    pub(in crate::ui::pages::plugin) online_logos: OnlineLogos,
    pub(in crate::ui::pages::plugin) search: String,
    pub(in crate::ui::pages::plugin) online_selected: Option<(String, String)>,
    pub(in crate::ui::pages) device: Option<(
        &'static padnorm_core::mapping::gamepad::models::DeviceDefinition,
        padnorm_core::mapping::gamepad::models::InputCapabilities,
    )>,
    pub(in crate::ui::pages::plugin) configurations: Configurations,
    pub(in crate::ui::pages::plugin) history: History<Configurations, (PathBuf, usize)>,
}

impl Page {
    pub(in crate::ui) fn new(commands: mpsc::Sender<Command>, wake: Wake, output: Output) -> Self {
        Self {
            output,
            registry: Arc::default(),
            pending_registry: None,
            commands,
            wake,
            selected: None,
            filter: Filter::All,
            sort: SortOrder::default(),
            collapsed: BTreeSet::new(),
            phases: BTreeMap::new(),
            diagnostics: Vec::new(),
            operation: Operation::default(),
            logos: BTreeMap::new(),
            button_icons: ButtonIcons::new(),
            icon_cache: Arc::default(),
            icon_diagnostics: BTreeMap::new(),
            online_logos: BTreeMap::new(),
            search: String::new(),
            online_selected: None,
            device: None,
            configurations: BTreeMap::new(),
            history: History::default(),
        }
    }

    pub(in crate::ui) fn registry(&self) -> &Arc<Registry> {
        &self.registry
    }

    pub(in crate::ui::pages::plugin) fn installed(&self, guid: &str) -> Option<&PluginEntry> {
        self.registry.installed(PluginSource::Online, guid)
    }

    /// 只跳过仓库条目已经展示的目录，同 GUID 的其他副本仍可按目录卸载。
    pub(in crate::ui::pages::plugin) fn unlisted_online_entries(
        &self,
        listed: BTreeSet<&Path>,
    ) -> impl Iterator<Item = &PluginEntry> {
        self.registry.entries().iter().filter(move |entry| {
            entry.source == PluginSource::Online && !listed.contains(entry.directory.as_path())
        })
    }

    pub(in crate::ui) fn set_registry(&mut self, registry: Arc<Registry>) -> Task<Message> {
        // 先结束当前操作，再切换可见快照，避免保存期间提前变更按钮状态。
        if self.operation.running() {
            self.pending_registry = Some(registry);
            return Task::none();
        }
        if Arc::ptr_eq(&self.registry, &registry) {
            return Task::none();
        }
        // 即使草稿已撤销为空，重做记录仍可能引用旧的配置声明。
        if self.history.can_undo() || self.history.can_redo() || !self.configurations.is_empty() {
            for entry in self
                .registry
                .entries()
                .iter()
                .filter(|entry| entry.is_registered())
            {
                let Some(previous) = entry
                    .manifest
                    .as_ref()
                    .filter(|item| item.config_file.is_some())
                else {
                    continue;
                };
                let unchanged = registry
                    .installed(entry.source, &previous.guid)
                    .filter(|new| new.is_registered() && new.directory == entry.directory)
                    .and_then(|new| new.manifest.as_ref())
                    .is_some_and(|new| {
                        previous.config_file == new.config_file
                            && self.registry.global_config(&previous.guid)
                                == registry.global_config(&new.guid)
                    });
                if !unchanged {
                    self.configurations.remove(&entry.directory);
                    self.history.clear();
                }
            }
        }
        self.registry = registry.clone();
        let selected = if let Some((_, guid)) = &self.online_selected {
            self.installed(guid)
        } else {
            self.registry.entries().iter().min_by_key(|entry| {
                (
                    self.selected.as_ref() != Some(&entry.directory),
                    !entry.is_registered(),
                )
            })
        };
        self.selected = selected.map(|entry| entry.directory.clone());
        let previous = self.icon_cache.clone();
        let source = registry.clone();
        background_task(
            Background::Detached,
            move |_| Ok(Box::new(LocalIcons::load(&source, &previous))),
            move |result| Message::LocalIcons(registry, result),
        )
    }

    pub(in crate::ui::pages::plugin) fn icon_diagnostics(
        &self,
        entry: &PluginEntry,
    ) -> &[Diagnostic] {
        self.icon_diagnostics
            .get(&entry.directory)
            .map_or(&[], Vec::as_slice)
    }

    pub(in crate::ui) fn status(
        &mut self,
        phases: Option<BTreeMap<String, PluginPhase>>,
        diagnostics: Option<Vec<Diagnostic>>,
    ) {
        if let Some(phases) = phases {
            self.phases = phases;
        }
        if let Some(diagnostics) = diagnostics {
            self.diagnostics = diagnostics;
        }
    }

    pub(in crate::ui) fn refresh_catalog(&mut self, catalog: &repository::Catalog) {
        let visible: BTreeSet<_> = catalog
            .indexes
            .iter()
            .filter(|index| index.source.enabled)
            .flat_map(|index| &index.plugins)
            .filter(|plugin| plugin.manifest().is_some())
            .map(repository::Plugin::release)
            .collect();
        self.online_logos
            .retain(|release, _| visible.contains(release));
    }

    pub(in crate::ui) fn online_logos(&self) -> &OnlineLogos {
        &self.online_logos
    }

    pub(in crate::ui) fn set_online_logo(
        &mut self,
        release: repository::Release,
        logo: image::Handle,
    ) {
        self.online_logos.insert(release, logo);
    }

    pub(in crate::ui) fn end_edit(&mut self) {
        self.history.end_edit();
    }

    pub(in crate::ui) fn update(&mut self, message: Message) -> Task<Message> {
        let mut changes = Vec::new();
        match message {
            Message::Select(path) => {
                self.selected = Some(path);
                self.online_selected = None;
                return Task::none();
            }
            Message::SelectOnline(source, guid) => {
                self.selected = self.installed(&guid).map(|entry| entry.directory.clone());
                self.online_selected = Some((source, guid));
                return Task::none();
            }
            Message::Search(value) => {
                self.search = value;
                return Task::none();
            }
            Message::ToggleGroup(source) => {
                if !self.collapsed.remove(&source) {
                    self.collapsed.insert(source);
                }
                return Task::none();
            }
            Message::Filter(filter) => {
                self.filter = filter;
                return Task::none();
            }
            Message::Sort(order) => {
                self.sort = order;
                return Task::none();
            }
            Message::Finished => {
                self.operation.finish();
                if let Some(registry) = self.pending_registry.take() {
                    return self.set_registry(registry);
                }
                return Task::none();
            }
            Message::LocalIcons(registry, result) => {
                // 多次刷新可并行读取，只应用当前注册快照对应的纹理和警告。
                if Arc::ptr_eq(&self.registry, &registry) {
                    match result {
                        Ok(icons) => {
                            self.icon_cache = Arc::new(icons.cache);
                            self.logos = icons.logos;
                            self.button_icons = icons.buttons;
                            self.icon_diagnostics = icons.diagnostics;
                        }
                        Err(error) => self.output.warning(Category::Plugin, error),
                    }
                }
                return Task::none();
            }
            _ if self.operation.running() => return Task::none(),
            Message::Configure(path, index, control) => {
                let Some(manifest) = self
                    .registry
                    .entries()
                    .iter()
                    .find(|entry| entry.directory == path && entry.is_registered())
                    .and_then(|entry| entry.manifest.as_ref())
                else {
                    return Task::none();
                };
                let saved = self.registry.global_config(&manifest.guid);
                let mut draft = self.configurations.get(&path).unwrap_or(&saved).clone();
                let Some(field) = draft.fields.get_mut(index) else {
                    return Task::none();
                };
                let merge =
                    matches!(control, ConfigControl::Slider { .. }).then(|| (path.clone(), index));
                field.control = control;
                let before = self.configurations.clone();
                if draft == saved {
                    self.configurations.remove(&path);
                } else {
                    self.configurations.insert(path, draft);
                }
                self.history.record(before, &self.configurations, merge);
                return Task::none();
            }
            Message::Undo | Message::Redo => {
                let current = self.configurations.clone();
                let restored = if matches!(message, Message::Undo) {
                    self.history.undo(current)
                } else {
                    self.history.redo(current)
                };
                if let Some(drafts) = restored {
                    self.configurations = drafts;
                }
                return Task::none();
            }
            Message::Reload => {
                self.configurations.clear();
                self.history.clear();
                return Task::none();
            }
            Message::Save => {
                for entry in self.registry.entries() {
                    if let Some(draft) = self.configurations.get(&entry.directory)
                        && let Some(manifest) = &entry.manifest
                    {
                        changes.push((
                            entry.directory.clone(),
                            self.registry.global_config(&manifest.guid),
                            draft.clone(),
                        ));
                    }
                }
                if changes.is_empty() {
                    return Task::none();
                }
            }
            _ => {}
        }
        let wake = self.wake.clone();
        let commands = self.commands.clone();
        let output = self.output.clone();
        self.operation.run((), || {
            background_task(
                Background::Save(Category::Plugin, self.output.clone()),
                move |_| match message {
                    Message::Toggle(id, enabled) => {
                        plugins::set_enabled(&id, enabled, &commands, &wake, &output)
                    }
                    Message::Install => match dialog::choose_manifest()? {
                        Some(path) => plugins::install(&path, &commands, &wake, &output),
                        None => Ok(()),
                    },
                    Message::Uninstall(path) => {
                        plugins::uninstall(&path, &commands, &wake, &output)
                    }
                    Message::Download(plugin) => {
                        plugins::install_online(&plugin, &commands, &wake, &output)
                    }
                    Message::Save => {
                        for (path, expected, configuration) in changes {
                            plugins::save_configuration(
                                &path,
                                &expected,
                                configuration,
                                &wake,
                                &output,
                            )?;
                        }
                        Ok(())
                    }
                    _ => unreachable!("仅文件和启停操作进入后台"),
                },
                |_| Message::Finished,
            )
        })
    }
}

#[cfg(test)]
#[path = "../../../../../tests/src/ui/pages/plugin/state/page_test.rs"]
mod tests;
