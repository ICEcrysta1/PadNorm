//! 插件页状态、注册快照与后台操作。

use std::collections::BTreeMap;
use std::collections::BTreeSet;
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
use padnorm_plugin_api::Configuration;

use super::super::images::ButtonIcons;
use super::super::images::IconCache;
use super::super::images::LocalIcons;
use super::Filter;
use super::Message;
use super::SortOrder;
use crate::ui::dialog;
use crate::ui::task::Operation;
use crate::ui::task::background_task;

pub(in crate::ui) type OnlineLogos = BTreeMap<repository::Release, image::Handle>;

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
    pub(in crate::ui::pages::plugin) local_search: String,
    pub(in crate::ui::pages::plugin) phases: BTreeMap<String, PluginPhase>,
    pub(in crate::ui::pages::plugin) diagnostics: Vec<Diagnostic>,
    pub(in crate::ui::pages::plugin) operation: Operation,
    pub(in crate::ui::pages::plugin) logos: BTreeMap<PathBuf, image::Handle>,
    pub(in crate::ui) button_icons: ButtonIcons,
    icon_cache: Arc<IconCache>,
    icon_diagnostics: BTreeMap<PathBuf, Vec<Diagnostic>>,
    pub(in crate::ui::pages::plugin) online_logos: OnlineLogos,
    pub(in crate::ui::pages::plugin) online_filter: Filter,
    pub(in crate::ui::pages::plugin) online_sort: SortOrder,
    pub(in crate::ui::pages::plugin) search: String,
    pub(in crate::ui::pages::plugin) online_selected: Option<(String, String)>,
    pub(in crate::ui::pages::plugin) device: Option<(
        &'static padnorm_core::mapping::gamepad::models::DeviceDefinition,
        padnorm_core::mapping::gamepad::models::InputCapabilities,
    )>,
    pub(in crate::ui::pages::plugin) configurations: BTreeMap<PathBuf, Configuration>,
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
            local_search: String::new(),
            phases: BTreeMap::new(),
            diagnostics: Vec::new(),
            operation: Operation::default(),
            logos: BTreeMap::new(),
            button_icons: ButtonIcons::new(),
            icon_cache: Arc::default(),
            icon_diagnostics: BTreeMap::new(),
            online_logos: BTreeMap::new(),
            online_filter: Filter::All,
            online_sort: SortOrder::default(),
            search: String::new(),
            online_selected: None,
            device: None,
            configurations: BTreeMap::new(),
        }
    }

    pub(in crate::ui) fn registry(&self) -> &Arc<Registry> {
        &self.registry
    }

    pub(in crate::ui::pages::plugin) fn installed(&self, guid: &str) -> Option<&PluginEntry> {
        self.registry.installed(PluginSource::Online, guid)
    }

    /// 本地库按目录展示，在线库按 GUID 展示，清单不可读的目录仍可单独卸载。
    pub(in crate::ui::pages::plugin) fn listed_entries(&self) -> impl Iterator<Item = &PluginEntry> {
        self.registry.entries().iter().filter(|entry| {
            entry.source == PluginSource::Offline
                || entry.manifest.as_ref().is_none_or(|manifest| {
                    self.installed(&manifest.guid)
                        .is_some_and(|installed| installed.directory == entry.directory)
                })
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
        // 在替换快照前核对配置基线，防止旧草稿覆盖更新后的插件声明。
        self.configurations.retain(|directory, draft| {
            let Some(manifest) = registry
                .entries()
                .iter()
                .find(|entry| &entry.directory == directory && entry.is_registered())
                .and_then(|entry| entry.manifest.as_ref())
            else {
                return false;
            };
            let Some(previous) = self
                .registry
                .entries()
                .iter()
                .find(|entry| &entry.directory == directory && entry.is_registered())
                .and_then(|entry| entry.manifest.as_ref())
            else {
                return false;
            };
            let baseline = self.registry.configuration(&previous.guid);
            previous.guid == manifest.guid
                && previous.config == manifest.config
                && baseline == registry.configuration(&manifest.guid)
                && baseline != *draft
        });
        self.registry = registry.clone();
        let selected = if let Some((_, guid)) = &self.online_selected {
            self.installed(guid)
        } else {
            self.listed_entries()
                .find(|entry| self.selected.as_ref() == Some(&entry.directory))
                .or_else(|| self.listed_entries().next())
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

    pub(in crate::ui) fn select_device(
        &mut self,
        device: Option<&padnorm_core::mapping::gamepad::DeviceStatus>,
    ) {
        self.device = device.map(|device| (device.info.model, device.info.capabilities));
    }

    pub(in crate::ui) fn update(
        &mut self,
        message: Message,
        registry_operation_finished: &mut bool,
    ) -> Task<Message> {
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
            Message::LocalSearch(value) => {
                self.local_search = value;
                return Task::none();
            }
            Message::OnlineFilter(filter) => {
                self.online_filter = filter;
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
            Message::OnlineSort(order) => {
                self.online_sort = order;
                return Task::none();
            }
            Message::Finished => {
                *registry_operation_finished = true;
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
                if let Some(manifest) = self
                    .registry
                    .entries()
                    .iter()
                    .find(|entry| entry.directory == path)
                    .and_then(|entry| entry.manifest.as_ref())
                {
                    let draft = self
                        .configurations
                        .entry(path)
                        .or_insert_with(|| self.registry.configuration(&manifest.guid));
                    if let Some(field) = draft.fields.get_mut(index) {
                        field.control = control;
                    }
                }
                return Task::none();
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
                        Some(path) => plugins::install(&path, &wake, &output),
                        None => Ok(()),
                    },
                    Message::Uninstall(path) => {
                        plugins::uninstall(&path, &commands, &wake, &output)
                    }
                    Message::Download(plugin) => {
                        plugins::install_online(&plugin, &commands, &wake, &output)
                    }
                    Message::SaveConfiguration(path, expected, configuration) => {
                        plugins::save_configuration(&path, &expected, configuration, &wake, &output)
                    }
                    _ => unreachable!("仅文件和启停操作进入后台"),
                },
                |_| Message::Finished,
            )
        })
    }

    pub(in crate::ui::pages::plugin) fn enabled(&self, entry: &PluginEntry) -> bool {
        self.registry.entry_enabled(entry)
    }
}

#[cfg(test)]
#[path = "../../../../../tests/src/ui/pages/plugin/state/page_test.rs"]
mod tests;
