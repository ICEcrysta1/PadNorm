//! 插件页状态、注册快照与后台操作。

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use iced_controls::graphics::rgba_handle;
use iced_controls::render::image;
use iced_controls::runtime::Subscription;
use iced_controls::runtime::Task;
use iced_controls::runtime::futures::SinkExt;
use padnorm_platform::wait::Wake;
use padnorm_plugin_api::Configuration;
use padnorm_plugin_api::Diagnostic;

use super::Filter;
use super::Message;
use super::SortOrder;
use crate::files::background::Background;
use crate::files::dialog;
use crate::mapping::gamepad::Command;
use crate::messages::Category;
use crate::plugins::PluginEntry;
use crate::plugins::PluginSource;
use crate::plugins::PngIcon;
use crate::plugins::Registry;
use crate::plugins::manager;
use crate::plugins::repository;
use crate::plugins::runtime::PluginPhase;
use crate::ui::task::Operation;
use crate::ui::task::background_task;

pub(in crate::ui) type ButtonIcons = BTreeMap<crate::plugins::ButtonTarget, PngHandle>;

/// 纹理跟随注册表或在线快照中已解码的素材身份。
#[derive(Clone)]
pub(in crate::ui) struct PngHandle {
    asset: Arc<PngIcon>,
    pub(in crate::ui) handle: image::Handle,
}

impl PngHandle {
    fn reuse(asset: &Arc<PngIcon>, previous: Option<&Self>) -> Self {
        previous
            .filter(|cached| Arc::ptr_eq(&cached.asset, asset))
            .cloned()
            .unwrap_or_else(|| Self {
                asset: asset.clone(),
                handle: rgba_handle(asset.width, asset.height, asset.rgba.clone()),
            })
    }
}

#[derive(Clone)]
pub(in crate::ui) struct Page {
    registry: Arc<Registry>,
    commands: mpsc::Sender<Command>,
    wake: Wake,
    pub(in crate::ui::pages::plugin) selected: Option<PathBuf>,
    pub(in crate::ui::pages::plugin) filter: Filter,
    pub(in crate::ui::pages::plugin) sort: SortOrder,
    pub(in crate::ui::pages::plugin) local_search: String,
    pub(in crate::ui::pages::plugin) phases: BTreeMap<String, PluginPhase>,
    pub(in crate::ui::pages::plugin) diagnostics: Vec<Diagnostic>,
    pub(in crate::ui::pages::plugin) operation: Operation,
    pub(in crate::ui::pages::plugin) logos: BTreeMap<PathBuf, PngHandle>,
    pub(in crate::ui) button_icons: ButtonIcons,
    pub(in crate::ui::pages::plugin) online_logos: BTreeMap<repository::Release, PngHandle>,
    online_entry_indices: BTreeMap<String, usize>,
    pub(in crate::ui::pages::plugin) online_filter: Filter,
    pub(in crate::ui::pages::plugin) online_sort: SortOrder,
    pub(in crate::ui::pages::plugin) search: String,
    pub(in crate::ui::pages::plugin) online_selected: Option<(String, String)>,
    pub(in crate::ui::pages::plugin) device: Option<(
        &'static crate::mapping::gamepad::device::models::DeviceDefinition,
        crate::mapping::gamepad::device::models::InputCapabilities,
    )>,
    pub(in crate::ui::pages::plugin) configurations: BTreeMap<PathBuf, Configuration>,
}

impl Page {
    pub(in crate::ui) fn new(commands: mpsc::Sender<Command>, wake: Wake) -> Self {
        let mut page = Self {
            registry: Arc::default(),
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
            online_logos: BTreeMap::new(),
            online_entry_indices: BTreeMap::new(),
            online_filter: Filter::All,
            online_sort: SortOrder::default(),
            search: String::new(),
            online_selected: None,
            device: None,
            configurations: BTreeMap::new(),
        };
        page.refresh();
        page
    }

    pub(in crate::ui) fn registry(&self) -> &Arc<Registry> {
        &self.registry
    }

    pub(in crate::ui::pages::plugin) fn installed(&self, guid: &str) -> Option<&PluginEntry> {
        self.online_entry_indices
            .get(guid)
            .map(|&index| &self.registry.entries()[index])
    }

    fn refresh(&mut self) {
        if let Some(registry) = crate::plugins::registry_snapshot() {
            self.refresh_registry(registry);
        }
    }

    fn refresh_registry(&mut self, registry: Arc<Registry>) {
        if !Arc::ptr_eq(&self.registry, &registry) || self.logos.is_empty() {
            self.online_entry_indices.clear();
            for (index, entry) in registry.entries().iter().enumerate() {
                if entry.source == PluginSource::Online
                    && let Some(manifest) = &entry.manifest
                {
                    // 保留目录顺序中的首个条目，包括有声明的注册失败项。
                    self.online_entry_indices
                        .entry(manifest.guid.clone())
                        .or_insert(index);
                }
            }
            let previous = std::mem::take(&mut self.button_icons);
            self.button_icons = registry
                .button_targets()
                .iter()
                .filter_map(|target| {
                    registry
                        .button_icon(target)
                        .map(|icon| (target.clone(), PngHandle::reuse(icon, previous.get(target))))
                })
                .collect();
            let previous = std::mem::take(&mut self.logos);
            self.logos = registry
                .entries()
                .iter()
                .filter_map(|entry| {
                    registry.logo_asset(entry).map(|icon| {
                        (
                            entry.directory.clone(),
                            PngHandle::reuse(icon, previous.get(&entry.directory)),
                        )
                    })
                })
                .collect();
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
        self.registry = registry;
        if !self
            .registry
            .entries()
            .iter()
            .any(|entry| self.selected.as_ref() == Some(&entry.directory))
        {
            self.selected = self
                .registry
                .entries()
                .first()
                .map(|entry| entry.directory.clone());
        }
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
        let previous = std::mem::take(&mut self.online_logos);
        self.online_logos = catalog
            .indexes
            .iter()
            .filter(|index| index.source.enabled)
            .flat_map(|index| &index.plugins)
            .filter_map(|plugin| {
                plugin.logo().map(|icon| {
                    let handle = PngHandle::reuse(icon, previous.get(plugin.release()));
                    (plugin.release().clone(), handle)
                })
            })
            .collect();
    }

    pub(in crate::ui) fn select_device(
        &mut self,
        device: Option<&crate::mapping::gamepad::DeviceStatus>,
    ) {
        self.device = device.and_then(|device| {
            device
                .info
                .model
                .map(|model| (model, device.info.capabilities))
        });
    }

    pub(in crate::ui) fn subscription(&self) -> Subscription<Message> {
        // 注册表代数变化才发消息刷新，空转不再触发整窗 view 重建（与设备线程跳过
        // 未变化代数的做法一致）；订阅建立时先发一次，为插件和映射视图提供当前快照。
        Subscription::run(|| {
            iced_controls::runtime::stream::channel(1, async move |mut output| {
                let mut version = crate::plugins::registry_version();
                let _ = output.send(Message::Tick).await;
                loop {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    let current = crate::plugins::registry_version();
                    if current != version {
                        version = current;
                        let _ = output.send(Message::Tick).await;
                    }
                }
            })
        })
    }

    pub(in crate::ui) fn update(
        &mut self,
        message: Message,
        registry_operation_finished: &mut bool,
    ) -> Task<Message> {
        match message {
            Message::Tick => {
                // 写入结果由 Finished 一次发布，避免保存按钮先切换动作再解除锁定。
                if !self.operation.running() {
                    self.refresh();
                }
                return Task::none();
            }
            Message::Select(path) => {
                self.selected = Some(path);
                self.online_selected = None;
                return Task::none();
            }
            Message::SelectOnline(source, guid) => {
                self.selected = self
                    .registry
                    .entries()
                    .iter()
                    .find(|entry| {
                        entry.source == PluginSource::Online
                            && entry
                                .manifest
                                .as_ref()
                                .is_some_and(|item| item.guid == guid)
                    })
                    .map(|entry| entry.directory.clone());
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
                self.refresh();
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
        self.operation.run((), || {
            background_task(
                Background::Save(Category::Plugin),
                move |_| match message {
                    Message::Toggle(id, enabled) => {
                        manager::set_enabled(&id, enabled, &commands, &wake)
                    }
                    Message::Install => match dialog::choose_manifest()? {
                        Some(path) => manager::install(&path, &wake),
                        None => Ok(()),
                    },
                    Message::Uninstall(path) => manager::uninstall(&path, &commands, &wake),
                    Message::Download(plugin) => manager::install_online(&plugin, &commands, &wake),
                    Message::SaveConfiguration(path, expected, configuration) => {
                        manager::save_configuration(&path, &expected, configuration, &wake)
                    }
                    _ => unreachable!("仅文件和启停操作进入后台"),
                },
                |_| Message::Finished,
            )
        })
    }

    pub(in crate::ui::pages::plugin) fn enabled(&self, entry: &PluginEntry) -> bool {
        entry.is_registered()
            && entry
                .manifest
                .as_ref()
                .is_some_and(|item| self.registry.enabled(&item.guid))
    }
}

#[cfg(test)]
#[path = "../../../../../tests/src/ui/pages/plugin/state/page_test.rs"]
mod tests;
