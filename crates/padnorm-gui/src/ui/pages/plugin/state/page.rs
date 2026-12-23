//! 插件页状态、注册快照与后台操作。

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc;

use iced_controls::layout::Expansion;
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
use padnorm_core::plugins::repository::Catalog;
use padnorm_core::plugins::repository::Plugin;
use padnorm_core::plugins::repository::Source;
use padnorm_platform::wait::Wake;
use padnorm_plugin_api::ConfigControl;
use padnorm_plugin_api::ConfigForm;

use super::Filter;
use super::Message;
use super::Selection;
use super::SortOrder;
use super::local::LocalAssets;
use super::readme::Document;
use crate::ui::app::dialog;
use crate::ui::app::task::Operation;
use crate::ui::app::task::background_task;
use crate::ui::workspace::History;

type Configurations = BTreeMap<PathBuf, ConfigForm>;

#[derive(Clone)]
pub(in crate::ui) struct Page {
    output: Output,
    registry: Arc<Registry>,
    pending_registry: Option<Arc<Registry>>,
    commands: mpsc::Sender<Command>,
    wake: Wake,
    pub(in crate::ui::pages::plugin) selected: Option<Selection>,
    pub(in crate::ui::pages::plugin) filter: Filter,
    pub(in crate::ui::pages::plugin) sort: SortOrder,
    pub(in crate::ui::pages::plugin) sections: BTreeMap<PluginSource, Expansion>,
    pub(in crate::ui::pages::plugin) phases: BTreeMap<String, PluginPhase>,
    pub(in crate::ui::pages::plugin) diagnostics: Vec<Diagnostic>,
    pub(in crate::ui::pages::plugin) operation: Operation,
    pub(in crate::ui) local: Arc<LocalAssets>,
    pub(super) document: Option<Box<Document>>,
    pub(super) readme_generation: u64,
    pub(in crate::ui::pages::plugin) search: String,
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
            sections: BTreeMap::new(),
            phases: BTreeMap::new(),
            diagnostics: Vec::new(),
            operation: Operation::default(),
            local: Arc::default(),
            document: None,
            readme_generation: 0,
            search: String::new(),
            device: None,
            configurations: BTreeMap::new(),
            history: History::default(),
        }
    }

    pub(in crate::ui) fn registry(&self) -> &Arc<Registry> {
        &self.registry
    }

    pub(in crate::ui::pages::plugin) fn online_plugins<'a>(
        &'a self,
        catalog: &'a Catalog,
    ) -> impl Iterator<Item = (&'a Source, &'a Plugin, Option<&'a PluginEntry>)> {
        let registry = self.registry();
        catalog
            .indexes
            .iter()
            .filter(|index| index.source.enabled)
            .flat_map(|index| {
                index
                    .plugins
                    .iter()
                    .map(move |plugin| (&index.source, plugin))
            })
            .filter_map(move |(source, plugin)| {
                let release = plugin.release();
                // 未安装时保留各仓库的条目。已安装但没有来源记录时只能按目录管理。
                let installed = if registry
                    .installed(PluginSource::Online, &release.guid)
                    .is_some()
                {
                    Some(registry.online_entry(&source.url, &release.guid, &release.id)?)
                } else {
                    None
                };
                Some((source, plugin, installed))
            })
    }

    pub(in crate::ui::pages::plugin) fn selected_entry(&self) -> Option<&PluginEntry> {
        match self.selected.as_ref()? {
            Selection::Directory(path) => self
                .registry
                .entries()
                .iter()
                .find(|entry| &entry.directory == path),
            Selection::Online { source, guid, id } => self.registry.online_entry(source, guid, id),
        }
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
        let editing =
            self.history.can_undo() || self.history.can_redo() || !self.configurations.is_empty();
        let by_path: BTreeMap<_, _> = registry
            .entries()
            .iter()
            .map(|entry| (&entry.directory, entry))
            .collect();
        for entry in self.registry.entries() {
            let Some(previous) = &entry.manifest else {
                continue;
            };
            let current = by_path
                .get(&entry.directory)
                .filter(|new| new.matches_identity(&previous.guid, &previous.id));
            if current.is_none() {
                // 后台读取新资源完成前，也不能沿用原目录中另一插件的图标与诊断。
                let local = Arc::make_mut(&mut self.local);
                local.logos.remove(&entry.directory);
                local.sizes.remove(&entry.directory);
                local.diagnostics.remove(&entry.directory);
                local
                    .cache
                    .retain(|path, _| !path.starts_with(&entry.directory));
            }
            if !entry.is_registered() {
                continue;
            }
            let current = current
                .filter(|new| new.is_registered())
                .and_then(|new| new.manifest.as_deref());
            if current.is_none() {
                Arc::make_mut(&mut self.local)
                    .buttons
                    .retain(|target, _| target.key().plugin != previous.guid);
                self.phases.remove(&previous.guid);
                self.diagnostics
                    .retain(|item| item.plugin.as_ref() != Some(&previous.guid));
            }
            if editing
                && previous.config_file.is_some()
                && (current.and_then(|new| new.config_file.as_ref())
                    != previous.config_file.as_ref()
                    || self.registry.global_config(&previous.guid)
                        != registry.global_config(&previous.guid))
            {
                self.configurations.remove(&entry.directory);
                self.history.clear();
            }
        }
        self.registry = registry.clone();
        // 在线选择按插件身份解析当前安装目录，只有目录选择失效才需要重新选中。
        if !matches!(self.selected, Some(Selection::Online { .. }))
            && self.selected_entry().is_none()
        {
            self.selected = registry
                .entries()
                .iter()
                .min_by_key(|entry| !entry.is_registered())
                .map(|entry| Selection::Directory(entry.directory.clone()));
        }
        let previous = self.local.clone();
        let source = registry.clone();
        background_task(
            Background::Detached,
            move || Ok(Arc::new(LocalAssets::load(&source, &previous.cache))),
            move |result| Message::LocalAssets(registry, result),
        )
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

    pub(in crate::ui) fn end_edit(&mut self) {
        self.history.end_edit();
    }

    pub(in crate::ui) fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Select(selection) => self.selected = Some(selection),
            Message::Search(value) => self.search = value,
            Message::ToggleGroup(source) => self.sections.entry(source).or_default().toggle(),
            Message::Filter(filter) => self.filter = filter,
            Message::Sort(order) => self.sort = order,
            Message::Finished => {
                self.operation.finish();
                if let Some(registry) = self.pending_registry.take() {
                    return self.set_registry(registry);
                }
            }
            Message::LocalAssets(registry, result) => {
                // 多次刷新可并行读取，只应用当前注册快照对应的资源和大小。
                if Arc::ptr_eq(&self.registry, &registry) {
                    match result {
                        Ok(local) => self.local = local,
                        Err(error) => self.output.warning(Category::Plugin, error),
                    }
                }
            }
            Message::ReadmeLoaded(document) => self.apply_readme(document),
            _ if self.operation.running() => return Task::none(),
            Message::OpenLink(url) => return dialog::open_link(url, self.output.clone()),
            Message::Configure(registry, path, index, control) => {
                if !Arc::ptr_eq(&self.registry, &registry) {
                    return Task::none();
                }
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
            }
            Message::Undo => {
                self.history.undo(&mut self.configurations);
            }
            Message::Redo => {
                self.history.redo(&mut self.configurations);
            }
            Message::DiscardChanges => {
                self.configurations.clear();
                self.history.clear();
            }
            Message::Save => {
                let mut changes = Vec::new();
                for entry in self.registry.entries() {
                    if let Some(draft) = self.configurations.get(&entry.directory)
                        && let Some(manifest) = &entry.manifest
                    {
                        changes.push((
                            entry.clone(),
                            self.registry.global_config(&manifest.guid),
                            draft.clone(),
                        ));
                    }
                }
                if changes.is_empty() {
                    return Task::none();
                }
                return self.run(move |_, wake, output| {
                    for (entry, expected, configuration) in changes {
                        plugins::save_configuration(
                            &entry,
                            &expected,
                            configuration,
                            wake,
                            output,
                        )?;
                    }
                    Ok(())
                });
            }
            Message::SetEnabled(entry, enabled) => {
                return self.run(move |commands, wake, output| {
                    plugins::set_enabled(&entry, enabled, commands, wake, output)
                });
            }
            Message::InstallLocal => {
                return self.run(|commands, wake, output| match dialog::choose_manifest()? {
                    Some(path) => plugins::install(&path, commands, wake, output),
                    None => Ok(()),
                });
            }
            Message::Uninstall(entry) => {
                return self.run(move |commands, wake, output| {
                    plugins::uninstall(&entry, commands, wake, output)
                });
            }
            Message::InstallOnline(source, plugin) => {
                return self.run(move |commands, wake, output| {
                    plugins::install_online(&source, &plugin, commands, wake, output)
                });
            }
        }
        Task::none()
    }

    fn run(
        &mut self,
        work: impl FnOnce(&mpsc::Sender<Command>, &Wake, &Output) -> std::io::Result<()>
        + Send
        + 'static,
    ) -> Task<Message> {
        self.operation.run((), || {
            let commands = self.commands.clone();
            let wake = self.wake.clone();
            let output = self.output.clone();
            background_task(
                Background::Save(Category::Plugin, output.clone()),
                move || work(&commands, &wake, &output),
                |_| Message::Finished,
            )
        })
    }
}

#[cfg(test)]
#[path = "../../../../../tests/src/ui/pages/plugin/state/page_test.rs"]
mod tests;
