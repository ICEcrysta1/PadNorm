//! 本地与在线插件管理；复用仓库清单，文件操作由后台任务完成。

use crate::assets::action;
use crate::assets::navigation;
use crate::assets::status;
use crate::i18n::display::detail;
use crate::i18n::display::plugin_id;
use crate::i18n::display::version;
use crate::i18n::localized_text;
use crate::i18n::message;
use crate::mapping::gamepad::Command;
use crate::messages::Category;
use crate::plugins::PluginEntry;
use crate::plugins::PluginSource;
use crate::plugins::Registry;
use crate::plugins::manager;
use crate::plugins::repository;
use crate::plugins::runtime::PluginPhase;
use crate::plugins::runtime::Wake;
use crate::settings::file::Background;
use crate::ui::controls;
use crate::ui::task::Operation;
use crate::ui::task::background_task;
use crate::ui::theme::Palette;
use crate::ui::theme::{self};
use controls::PngHandle;
use controls::operation_icon;
use iced::Border;
use iced::Element;
use iced::Fill;
use iced::Font;
use iced::Pixels;
use iced::Subscription;
use iced::Task;
use iced::font;
use iced::futures::SinkExt;
use iced::widget::Column;
use iced::widget::Space;
use iced::widget::column;
use iced::widget::container;
use iced::widget::row;
use padnorm_plugin_api::ConfigControl;
use padnorm_plugin_api::Configuration;
use padnorm_plugin_api::Diagnostic;
use padnorm_plugin_api::DiagnosticLevel;
use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use super::super::configuration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ui) enum Filter {
    All,
    Enabled,
    Disabled,
    Updates,
}
impl std::fmt::Display for Filter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::All => message::plugin_filter_all(),
            Self::Enabled => message::plugin_filter_enabled(),
            Self::Disabled => message::plugin_filter_disabled(),
            Self::Updates => message::plugin_filter_updates(),
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::ui) enum SortOrder {
    Name,
    Time,
    #[default]
    Recent,
}

impl SortOrder {
    fn label(self) -> &'static str {
        match self {
            Self::Name => message::plugin_sort_name(),
            Self::Time => message::plugin_sort_time(),
            Self::Recent => message::plugin_sort_recent(),
        }
    }
}

pub(in crate::ui) type ButtonIcons = BTreeMap<crate::plugins::ButtonTarget, PngHandle>;

#[derive(Clone)]
pub(in crate::ui) struct Page {
    registry: Arc<Registry>,
    commands: mpsc::Sender<Command>,
    wake: Wake,
    pub(super) selected: Option<PathBuf>,
    filter: Filter,
    sort: SortOrder,
    local_search: String,
    phases: BTreeMap<String, PluginPhase>,
    diagnostics: Vec<Diagnostic>,
    pub(super) operation: Operation,
    logos: BTreeMap<PathBuf, PngHandle>,
    pub(in crate::ui) button_icons: ButtonIcons,
    pub(super) online_logos: BTreeMap<repository::Release, PngHandle>,
    online_entry_indices: BTreeMap<String, usize>,
    pub(super) online_filter: Filter,
    pub(super) online_sort: SortOrder,
    pub(super) search: String,
    pub(super) online_selected: Option<(String, String)>,
    device: Option<(
        &'static crate::mapping::gamepad::device::models::DeviceDefinition,
        crate::mapping::gamepad::device::models::InputCapabilities,
    )>,
    configurations: BTreeMap<PathBuf, Configuration>,
}

#[derive(Clone, Debug)]
pub(in crate::ui) enum Message {
    Select(PathBuf),
    Filter(Filter),
    Sort(SortOrder),
    Toggle(String, bool),
    Install,
    Uninstall(PathBuf),
    Search(String),
    LocalSearch(String),
    OnlineFilter(Filter),
    OnlineSort(SortOrder),
    SelectOnline(String, String),
    Download(repository::Plugin),
    Finished,
    Tick,
    Configure(PathBuf, usize, ConfigControl),
    SaveConfiguration(PathBuf, Configuration, Configuration),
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

    pub(super) fn installed(&self, guid: &str) -> Option<&PluginEntry> {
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
            iced::stream::channel(1, async move |mut output| {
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
                    Message::Install => match manager::choose_manifest()? {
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

    pub(super) fn enabled(&self, entry: &PluginEntry) -> bool {
        entry.is_registered()
            && entry
                .manifest
                .as_ref()
                .is_some_and(|item| self.registry.enabled(&item.guid))
    }

    pub(super) fn logo(
        &self,
        palette: Palette,
        entry: &PluginEntry,
        size: u32,
    ) -> Element<'static, Message> {
        let color = if self.enabled(entry) || self.selected.as_ref() == Some(&entry.directory) {
            palette.curve
        } else {
            palette.text
        };
        plugin_logo(self.logos.get(&entry.directory), size, color)
    }

    pub(in crate::ui) fn view<'a>(
        &'a self,
        palette: Palette,
        catalog: &'a repository::Catalog,
        refreshing: bool,
    ) -> Element<'a, crate::ui::pages::main_page::Message> {
        use crate::ui::pages::main_page::Message as MainMessage;
        let title = row![
            controls::label(palette, message::ui_plugin())
                .font(Font {
                    weight: font::Weight::Semibold,
                    ..theme::FONT
                })
                .size(24)
                .line_height(Pixels(35.0))
                .color(palette.text_bright)
                .width(Fill),
            controls::lock_input(
                refreshing,
                controls::button(
                    palette,
                    row![
                        operation_icon(action::REFRESH_CW, 14, palette.text_primary),
                        controls::label(palette, message::plugin_check_updates())
                    ]
                    .spacing(7)
                    .align_y(iced::Center),
                    controls::ButtonTone::Standard,
                )
                .height(38)
                .on_press(MainMessage::RefreshRepositories)
            ),
            controls::lock_input(
                self.operation.running(),
                controls::button(
                    palette,
                    row![
                        operation_icon(action::PLUS, 14, palette.success_foreground),
                        controls::label(palette, message::plugin_install_file())
                            .color_maybe(None::<iced::Color>)
                    ]
                    .spacing(7)
                    .align_y(iced::Center),
                    controls::ButtonTone::Success
                )
                .height(38)
                .on_press(MainMessage::Plugin(Message::Install))
            )
        ]
        .spacing(8)
        .align_y(iced::Center);
        let header = column![
            controls::caption(palette, message::plugin_breadcrumb()),
            title
        ]
        .spacing(5);
        let mut entries: Vec<_> = self
            .registry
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
                        .map_or(0, |item| self.registry.last_used(&item.guid))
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
        // 标题与下方内容保持 20px 留白，内容内部仍沿用 16px。
        let filters: Element<'_, Message> = column![status, filters].spacing(16).into();
        let content = column![header, filters.map(MainMessage::Plugin)].spacing(20);
        let entries: Element<'_, Message> =
            column![list, self.online_view(palette, catalog, refreshing)]
                .spacing(16)
                .into();
        controls::list_panel(palette, content, entries.map(MainMessage::Plugin))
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

    fn configuration_view<'a>(
        &'a self,
        palette: Palette,
        entry: &'a PluginEntry,
    ) -> Option<Element<'a, Message>> {
        let manifest = entry.manifest.as_ref().expect("有效插件声明");
        let saved = self.registry.configuration(&manifest.guid);
        if saved.fields.is_empty() {
            return None;
        }
        let configuration = self.configurations.get(&entry.directory).unwrap_or(&saved);
        Some(configuration::view(
            palette,
            Some(message::plugin_configuration()),
            &configuration.fields,
            manifest.default_language.as_deref(),
            self.device,
            |index, control| Message::Configure(entry.directory.clone(), index, control),
        ))
    }

    pub(in crate::ui) fn properties<'a>(
        &'a self,
        palette: Palette,
        catalog: &'a repository::Catalog,
    ) -> Element<'a, Message> {
        let online = self.online_selected.as_ref().and_then(|(source, guid)| {
            catalog
                .indexes
                .iter()
                .find(|index| index.source.enabled && &index.source.url == source)
                .and_then(|index| {
                    index
                        .plugins
                        .iter()
                        .find(|plugin| &plugin.release().guid == guid)
                        .map(|plugin| (&index.source, plugin))
                })
        });
        if let Some((source, plugin)) = online
            && self.installed(&plugin.release().guid).is_none()
        {
            return self.online_properties(palette, source, plugin);
        }
        let heading = row![
            controls::label(palette, message::plugin_details())
                .color(palette.text_bright)
                .width(Fill),
            operation_icon(status::INFO, 15, palette.text),
        ]
        .spacing(8)
        .align_y(iced::Center);
        let Some(entry) = (if let Some((_, guid)) = &self.online_selected {
            self.installed(guid)
        } else {
            self.registry
                .entries()
                .iter()
                .find(|entry| self.selected.as_ref() == Some(&entry.directory))
        }) else {
            return controls::property_panel(
                palette,
                column![
                    heading,
                    controls::caption(palette, message::plugin_select_hint())
                ]
                .spacing(14),
                Space::new(),
            );
        };
        let manifest = entry.manifest.as_deref();
        let summary = controls::selection_summary(
            palette,
            self.logo(palette, entry, 42),
            entry.name().into_owned(),
            Some(plugin_id(
                manifest.map_or(message::ui_unreadable(), |item| item.id.as_str()),
            )),
        );
        let online_metadata = online.or_else(|| {
            if entry.source != PluginSource::Online {
                return None;
            }
            catalog.indexes.iter().find_map(|index| {
                index
                    .plugins
                    .iter()
                    .find(|plugin| manifest.is_some_and(|item| item.guid == plugin.release().guid))
                    .map(|plugin| (&index.source, plugin))
            })
        });
        let source = match entry.source {
            PluginSource::Offline => message::ui_local(),
            PluginSource::Online => online_metadata.map_or(message::ui_online(), |(source, _)| {
                online_source_name(source)
            }),
        };
        let integration = integration(
            palette,
            source,
            manifest.map_or(message::ui_unreadable(), |item| item.guid.as_str()),
            [
                manifest.map_or("", |item| item.author.as_str()),
                online_metadata.map_or("", |(_, plugin)| plugin.listing.author.as_str()),
            ],
            [
                manifest.map_or("", |item| item.license.as_str()),
                online_metadata.map_or("", |(_, plugin)| plugin.listing.license.as_str()),
            ],
        );
        let capabilities = capabilities(palette, manifest);
        let mut state = column![
            controls::label(palette, message::plugin_integration_status()).color(palette.text)
        ]
        .spacing(10)
        .width(Fill);
        if entry.is_registered() {
            let manifest = manifest.expect("有效声明");
            let has_controls = !manifest.buttons.is_empty()
                || !manifest.sticks.is_empty()
                || !manifest.triggers.is_empty();
            let mut hints = Vec::new();
            if has_controls {
                hints.push(message::plugin_available_in_mapping());
            }
            if !manifest.themes.is_empty() {
                hints.push(message::plugin_available_in_themes());
            }
            hints.push(message::plugin_identity_hint());
            for text in hints {
                state = state.push(
                    row![
                        operation_icon(status::CIRCLE_CHECK, 13, palette.success_outline),
                        controls::caption(palette, text)
                    ]
                    .spacing(7)
                    .align_y(iced::Center),
                );
            }
            let status = if !has_controls && !manifest.themes.is_empty() {
                None
            } else if !self.enabled(entry) {
                Some((message::plugin_disabled(), palette.text))
            } else {
                match self.phases.get(&manifest.guid) {
                    Some(PluginPhase::Running) => {
                        Some((message::plugin_running(), palette.success_outline))
                    }
                    Some(PluginPhase::Starting) => Some((message::plugin_starting(), palette.text)),
                    // 失败原因由下方同一份分级诊断渲染，避免与运行状态重复。
                    Some(PluginPhase::Failed) => None,
                    None => Some((message::plugin_waiting_gamepad(), palette.text)),
                }
            };
            if let Some((text, color)) = status {
                state = state.push(controls::caption(palette, text).color(color));
            }
        }
        // 插件诊断属右侧栏详情信息，内联分级渲染，不走 messages 弹窗。
        let id = manifest.map(|item| item.guid.as_str());
        let mut diagnostics: Vec<_> = entry.diagnostics.iter().collect();
        for diagnostic in &self.diagnostics {
            if diagnostic.plugin.as_deref() == id
                && id.is_some()
                && entry.is_registered()
                && !diagnostics.contains(&diagnostic)
            {
                diagnostics.push(diagnostic);
            }
        }
        for diagnostic in diagnostics {
            let message: Element<'_, Message> = match diagnostic.level {
                DiagnosticLevel::Warning => controls::caption(palette, &diagnostic.message)
                    .color(palette.warning_text)
                    .into(),
                DiagnosticLevel::Error => row![
                    operation_icon(status::CIRCLE_X, 13, palette.danger),
                    controls::caption(palette, &diagnostic.message)
                        .color(palette.danger_text)
                        .width(Fill),
                ]
                .spacing(7)
                .align_y(iced::Center)
                .into(),
            };
            state = state.push(message);
        }
        let mut content = column![
            heading,
            summary,
            controls::divider(palette),
            integration,
            controls::divider(palette),
            capabilities,
            controls::divider(palette),
            state
        ]
        .spacing(14)
        .width(Fill);
        if entry.is_registered()
            && let Some(configuration) = self.configuration_view(palette, entry)
        {
            content = content.push(controls::divider(palette)).push(configuration);
        }
        let pending = self
            .configurations
            .get(&entry.directory)
            .filter(|configuration| {
                entry.is_registered()
                    && manifest.is_some_and(|manifest| {
                        self.registry.configuration(&manifest.guid) != **configuration
                    })
            });
        let (label, icon, tone, foreground, action) = if let Some(configuration) = pending {
            (
                message::plugin_config_save(),
                action::CHECK,
                controls::ButtonTone::SuccessOutline,
                palette.success_text,
                Message::SaveConfiguration(
                    entry.directory.clone(),
                    self.registry
                        .configuration(&manifest.expect("有效插件声明").guid),
                    configuration.clone(),
                ),
            )
        } else {
            (
                message::plugin_uninstall(),
                action::TRASH,
                controls::ButtonTone::WarningOutline,
                palette.warning_text,
                Message::Uninstall(entry.directory.clone()),
            )
        };
        let action = controls::button(
            palette,
            container(
                row![
                    operation_icon(icon, 14, foreground),
                    controls::label(palette, label).color(foreground),
                ]
                .spacing(8)
                .align_y(iced::Center),
            )
            .center_x(Fill),
            tone,
        )
        .width(Fill)
        .height(40)
        .padding([10, 0])
        .on_press(action);
        let mut footer = column![
            controls::caption(palette, message::plugin_uninstall_hint()).width(Fill),
            action
        ]
        .spacing(16)
        .width(Fill);
        if let Some((_, plugin)) = online
            && Self::has_update(plugin, Some(entry))
        {
            footer = footer.push(
                controls::button(
                    palette,
                    container(controls::label(
                        palette,
                        message::plugin_update_version(&plugin.release().version),
                    ))
                    .center_x(Fill),
                    controls::ButtonTone::Success,
                )
                .width(Fill)
                .height(40)
                .on_press(Message::Download(plugin.clone())),
            );
        }
        let locked = self.operation.running();
        controls::property_panel(
            palette,
            controls::lock_input(locked, content),
            controls::lock_input(locked, footer),
        )
    }
}

pub(super) fn plugin_logo(
    handle: Option<&PngHandle>,
    size: u32,
    color: iced::Color,
) -> Element<'static, Message> {
    if let Some(handle) = handle {
        controls::Graphic::square(controls::Icon::Png(handle.handle.clone()), size).into()
    } else {
        operation_icon(navigation::PLUGIN.as_bytes(), size, color).into()
    }
}

pub(super) fn capabilities(
    palette: Palette,
    manifest: Option<&padnorm_plugin_api::Manifest>,
) -> Element<'_, Message> {
    let mut capabilities =
        column![controls::label(palette, message::plugin_capabilities()).color(palette.text)]
            .spacing(10)
            .width(Fill);
    if let Some(manifest) = manifest {
        for (name, items) in [
            (message::plugin_buttons(), &manifest.buttons),
            (message::ui_stick(), &manifest.sticks),
            (message::ui_trigger(), &manifest.triggers),
        ] {
            for item in items {
                capabilities = capabilities.push(detail_row(
                    palette,
                    name,
                    localized_text(&item.name, manifest.default_language.as_deref()).to_owned(),
                ));
            }
        }
        for item in &manifest.themes {
            capabilities = capabilities.push(detail_row(
                palette,
                message::settings_color_theme(),
                localized_text(&item.name, manifest.default_language.as_deref()).to_owned(),
            ));
        }
        if manifest.buttons.is_empty()
            && manifest.sticks.is_empty()
            && manifest.triggers.is_empty()
            && manifest.themes.is_empty()
        {
            capabilities = capabilities.push(controls::caption(
                palette,
                message::plugin_no_extra_controls(),
            ));
        }
    } else {
        capabilities = capabilities.push(controls::caption(
            palette,
            message::plugin_unreadable_capabilities(),
        ));
    }
    capabilities.into()
}

pub(super) fn online_source_name(source: &repository::Source) -> &'static str {
    if source.is_official() {
        message::ui_official()
    } else {
        message::ui_third_party()
    }
}

pub(super) fn integration(
    palette: Palette,
    source: &str,
    guid: &str,
    authors: [&str; 2],
    licenses: [&str; 2],
) -> Element<'static, Message> {
    let author = authors
        .into_iter()
        .find(|author| !author.is_empty())
        .unwrap_or(message::ui_unspecified());
    let license = licenses
        .into_iter()
        .find(|license| !license.trim().is_empty())
        .unwrap_or(message::plugin_license_reserved());
    column![
        controls::label(palette, message::plugin_integration()).color(palette.text),
        detail_row(palette, message::ui_source(), source.to_owned()),
        detail_row(palette, message::ui_author(), author.to_owned()),
        detail_row(palette, message::plugin_license(), license.to_owned()),
        guid_row(palette, guid),
    ]
    .spacing(10)
    .width(Fill)
    .into()
}

pub(super) fn sort_menu(
    palette: Palette,
    current: SortOrder,
    on_select: fn(SortOrder) -> Message,
) -> Element<'static, Message> {
    let trigger = controls::button(
        palette,
        row![
            operation_icon(navigation::ARROW_DOWN_WIDE_NARROW, 16, palette.axis),
            controls::caption(palette, format!("· {}", current.label())),
        ]
        .spacing(6)
        .align_y(iced::Center),
        controls::ButtonTone::Text,
    )
    .padding(6)
    .on_press(());
    let item = |order: SortOrder| {
        controls::button(
            palette,
            controls::label(palette, order.label()).color(if order == current {
                palette.blue_text
            } else {
                palette.text_primary
            }),
            controls::ButtonTone::Menu,
        )
        .width(Fill)
        .padding([8.0, controls::POPUP_PADDING])
        .on_press(on_select(order))
    };
    controls::popup_panel(
        palette,
        trigger,
        column![
            item(SortOrder::Name),
            item(SortOrder::Time),
            item(SortOrder::Recent),
        ]
        .spacing(4)
        .width(94),
    )
}

pub(super) fn search_input(
    palette: Palette,
    value: &str,
    width: f32,
    on_input: fn(String) -> Message,
) -> iced::widget::TextInput<'_, Message> {
    controls::input(palette, message::plugin_search(), value)
        .width((width - 24.0).min(384.0))
        .size(12)
        .line_height(Pixels(17.0))
        .padding([6.5, 12.0])
        .on_input(on_input)
        .style(move |theme, status| {
            let mut style = controls::input_style(palette, theme, status);
            style.background = palette.panel.into();
            style.placeholder = palette.text_tertiary;
            style
        })
}

pub(super) fn matches_search(name: &str, id: Option<&str>, query: &str) -> bool {
    query.is_empty()
        || name.to_lowercase().contains(query)
        || id.is_some_and(|id| id.to_lowercase().contains(query))
}

fn guid_row(palette: Palette, guid: &str) -> Element<'static, Message> {
    // 在第三个连字符后固定分行，避免不同字符宽度和断词规则改变 GUID 分组。
    let value = guid.match_indices('-').nth(2).map_or_else(
        || guid.to_owned(),
        |(index, _)| format!("{}\n{}", &guid[..=index], &guid[index + 1..]),
    );
    detail_row(palette, "GUID", value)
}

fn detail_row<'a>(palette: Palette, name: &'a str, value: String) -> Element<'a, Message> {
    row![
        controls::caption(palette, name),
        controls::caption(palette, value)
            .color(palette.text_primary)
            .width(Fill)
            .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
            .align_x(iced::alignment::Horizontal::Right)
    ]
    .spacing(8)
    .width(Fill)
    .into()
}

#[cfg(test)]
#[path = "../../../../../tests/src/ui/pages/plugin/page/management_test.rs"]
mod tests;
