//! 本地与在线插件管理；复用仓库清单，文件操作由后台任务完成。

mod online;

use crate::{
    devices::{Command, Status},
    plugins::{
        PluginEntry, PluginSource, Registry, localized_text, manager, repository,
        runtime::{PluginPhase, Wake},
    },
    ui::{controls, theme},
};
use controls::operation_icon;
use iced::widget::{Column, Space, button, column, container, image, row, scrollable, svg};
use iced::{Border, Element, Fill, Font, Pixels, Subscription, Task, font};
use padnorm_plugin_api::{ConfigControl, Configuration, Diagnostic, DiagnosticLevel};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Arc, mpsc},
    time::Duration,
};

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
            Self::All => i18n!(filter_all),
            Self::Enabled => i18n!(filter_enabled),
            Self::Disabled => i18n!(filter_disabled),
            Self::Updates => i18n!(filter_updates),
        })
    }
}

#[derive(Clone)]
pub(in crate::ui) struct Page {
    registry: Arc<Registry>,
    commands: mpsc::Sender<Command>,
    wake: Wake,
    selected: Option<PathBuf>,
    filter: Filter,
    local_search: String,
    phases: BTreeMap<String, PluginPhase>,
    diagnostics: Vec<Diagnostic>,
    busy: bool,
    error: Option<String>,
    logos: BTreeMap<PathBuf, image::Handle>,
    online_logos: BTreeMap<String, (Arc<crate::plugins::PngIcon>, image::Handle)>,
    online_filter: Filter,
    search: String,
    online_selected: Option<(String, String)>,
    device: Option<&'static crate::devices::gamepad::DeviceDefinition>,
    connected: Vec<&'static str>,
    configurations: BTreeMap<PathBuf, Configuration>,
}

#[derive(Clone, Debug)]
pub(in crate::ui) enum Message {
    Select(PathBuf),
    Filter(Filter),
    Toggle(String, bool),
    Install,
    Uninstall(PathBuf),
    CheckUpdates,
    Search(String),
    LocalSearch(String),
    OnlineFilter(Filter),
    SelectOnline(String, String),
    Download(repository::Plugin),
    Finished(Result<(), String>),
    Tick,
    Configure(PathBuf, usize, ConfigControl),
    SaveConfiguration(PathBuf, Configuration, Configuration),
}

impl Page {
    pub(in crate::ui) fn new(commands: mpsc::Sender<Command>, wake: Wake) -> Self {
        let registry = crate::plugins::registry().expect("启动时已读取插件目录");
        let mut page = Self {
            registry,
            commands,
            wake,
            selected: None,
            filter: Filter::All,
            local_search: String::new(),
            phases: BTreeMap::new(),
            diagnostics: Vec::new(),
            busy: false,
            error: None,
            logos: BTreeMap::new(),
            online_logos: BTreeMap::new(),
            online_filter: Filter::All,
            search: String::new(),
            online_selected: None,
            device: None,
            connected: Vec::new(),
            configurations: BTreeMap::new(),
        };
        page.refresh();
        page
    }

    fn refresh(&mut self) {
        let registry = match crate::plugins::registry() {
            Ok(registry) => registry,
            Err(error) => {
                self.error = Some(error.to_string());
                return;
            }
        };
        self.refresh_registry(registry);
    }

    fn refresh_registry(&mut self, registry: Arc<Registry>) {
        if !Arc::ptr_eq(&self.registry, &registry) || self.logos.is_empty() {
            self.logos = registry
                .entries()
                .iter()
                .filter_map(|entry| {
                    registry.logo(entry).map(|icon| {
                        (
                            entry.directory.clone(),
                            image::Handle::from_rgba(icon.width, icon.height, icon.rgba.clone()),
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

    pub(in crate::ui) fn status(&mut self, status: &Status) {
        self.connected = status
            .devices
            .iter()
            .map(|device| device.model.id)
            .collect();
        self.phases.clone_from(&status.plugin_phases);
        self.diagnostics.clone_from(&status.plugin_diagnostics);
    }

    pub(in crate::ui) fn refresh_catalog(&mut self, catalog: &repository::Catalog) {
        let previous = std::mem::take(&mut self.online_logos);
        self.online_logos = catalog
            .indexes
            .iter()
            .filter(|index| index.source.enabled)
            .flat_map(|index| &index.plugins)
            .filter_map(|plugin| {
                plugin.logo.as_ref().map(|icon| {
                    let handle = previous
                        .get(&plugin.download_url)
                        .filter(|(cached, _)| Arc::ptr_eq(cached, icon))
                        .map_or_else(
                            || image::Handle::from_rgba(icon.width, icon.height, icon.rgba.clone()),
                            |(_, handle)| handle.clone(),
                        );
                    (plugin.download_url.clone(), (icon.clone(), handle))
                })
            })
            .collect();
    }

    pub(in crate::ui) fn select_device(
        &mut self,
        device: Option<&'static crate::devices::gamepad::DeviceDefinition>,
    ) {
        self.device = device;
    }

    pub(in crate::ui) fn subscription(&self) -> Subscription<Message> {
        iced::time::every(Duration::from_millis(250)).map(|_| Message::Tick)
    }

    pub(in crate::ui) fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Configure(path, index, control) if !self.busy => {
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
            // 主页面将此消息分派到设置页持有的共用仓库状态。
            Message::CheckUpdates => return Task::none(),
            Message::Tick => {
                self.refresh();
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
            Message::Finished(result) => {
                self.busy = false;
                self.error = result.err();
                self.refresh();
                return Task::none();
            }
            _ if self.busy => return Task::none(),
            _ => {}
        }
        self.busy = true;
        self.error = None;
        let wake = self.wake.clone();
        let commands = self.commands.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || match message {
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
                })
                .await
                .map_err(|error| error.to_string())?
                .map_err(|error| error.to_string())
            },
            Message::Finished,
        )
    }

    fn enabled(&self, entry: &PluginEntry) -> bool {
        entry.is_registered()
            && entry
                .manifest
                .as_ref()
                .is_some_and(|item| self.registry.enabled(&item.guid))
    }

    fn logo(&self, entry: &PluginEntry, size: u32) -> Element<'static, Message> {
        let color = if self.enabled(entry) || self.selected.as_ref() == Some(&entry.directory) {
            theme::curve()
        } else {
            theme::text()
        };
        plugin_logo(self.logos.get(&entry.directory), size, color)
    }

    pub(in crate::ui) fn view<'a>(
        &'a self,
        catalog: &'a repository::Catalog,
        refreshing: bool,
    ) -> Element<'a, Message> {
        let title = column![
            controls::caption(i18n!(plugins_breadcrumb)),
            controls::label(i18n!(plugin))
                .font(Font {
                    weight: font::Weight::Semibold,
                    ..theme::FONT
                })
                .size(24)
                .line_height(Pixels(35.0))
                .color(theme::text_bright()),
            controls::caption(i18n!(plugins_hint))
        ]
        .spacing(5);
        let header = row![
            title.width(Fill),
            controls::button(
                row![
                    operation_icon(
                        include_bytes!("../../assets/refresh-cw.svg"),
                        14,
                        theme::text_primary()
                    ),
                    controls::label(i18n!(check_updates))
                ]
                .spacing(7)
                .align_y(iced::Center),
                controls::ButtonTone::Standard,
            )
            .height(38)
            .on_press_maybe((!refreshing).then_some(Message::CheckUpdates)),
            controls::button(
                row![
                    operation_icon(
                        include_bytes!("../../assets/plus.svg"),
                        14,
                        theme::success_foreground()
                    ),
                    controls::label(i18n!(install_file)).color_maybe(None::<iced::Color>)
                ]
                .spacing(7)
                .align_y(iced::Center),
                controls::ButtonTone::Success
            )
            .height(38)
            .on_press_maybe((!self.busy).then_some(Message::Install))
        ]
        .spacing(8)
        .align_y(iced::Center);
        let mut entries: Vec<_> = self
            .registry
            .entries()
            .iter()
            .filter(|entry| entry.source == PluginSource::Offline)
            .collect();
        let total = entries.len();
        let count = entries.iter().filter(|entry| self.enabled(entry)).count();
        let status = iced::widget::responsive(move |size| {
            let search = search_input(&self.local_search, size.width, Message::LocalSearch);
            let title = row![
                operation_icon(
                    include_bytes!("../../assets/plugin.svg"),
                    14,
                    theme::curve()
                ),
                controls::label(i18n!(local_plugins)).color(theme::text_bright()),
            ]
            .spacing(9)
            .align_y(iced::Center);
            let state = controls::caption(if self.busy {
                i18n!(working).to_owned()
            } else {
                i18n!(enabled_count, count = count)
            })
            .color(theme::success_outline());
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
                .style(|_| container::Style {
                    background: Some(theme::control().into()),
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
                &[Filter::All, Filter::Enabled, Filter::Disabled],
                |filter| filter == self.filter,
                |filter| Some(Message::Filter(filter)),
                controls::SegmentedAppearance::Tabs
            )
            .width(237),
            Space::new().width(Fill),
            row![
                operation_icon(
                    include_bytes!("../../assets/arrow-down-wide-narrow.svg"),
                    13,
                    theme::text()
                ),
                controls::caption(i18n!(plugin_count_recent, total))
            ]
            .spacing(6)
            .align_y(iced::Center)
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
        entries.sort_by(|a, b| {
            let used = |entry: &PluginEntry| {
                entry
                    .manifest
                    .as_ref()
                    .map_or(0, |item| self.registry.last_used(&item.guid))
            };
            used(b)
                .cmp(&used(a))
                .then_with(|| a.directory.cmp(&b.directory))
        });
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
                container(controls::caption(format!(
                    "{} · {}",
                    if enabled {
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
            ];
            let mut items = Column::new().width(Fill);
            for entry in group {
                items = items.push(controls::divider()).push(self.entry(entry));
            }
            rows = rows.push(items.push(controls::divider()));
            list = list.push(rows);
        }
        if entries.is_empty() {
            list = list.push(controls::caption(if !query.is_empty() {
                i18n!(no_matching_plugins)
            } else if total == 0 {
                i18n!(no_local_plugins)
            } else if self.filter == Filter::Enabled {
                i18n!(no_enabled_plugins)
            } else {
                i18n!(no_disabled_plugins)
            }));
        }
        let mut content = column![header, status, filters].spacing(16);
        if let Some(error) = &self.error {
            content = content.push(controls::caption(error).color(theme::danger()));
        }
        let scrollbar_inset = theme::PANEL_RADIUS - theme::SCROLLBAR_WIDTH / 2.0;
        let scrollbar_space = theme::SCROLLBAR_WIDTH + 2.0 * scrollbar_inset;
        controls::panel(
            column![
                container(content).padding([0, 20]),
                scrollable(
                    container(column![list, self.online_view(catalog, refreshing)].spacing(16))
                        .width(Fill)
                        .padding(iced::Padding {
                            top: 0.0,
                            right: scrollbar_space,
                            bottom: 20.0 - scrollbar_inset,
                            left: 20.0,
                        }),
                )
                .height(Fill)
                .style(controls::scrollable_style)
                .direction(scrollable::Direction::Vertical(
                    scrollable::Scrollbar::default()
                        .width(theme::SCROLLBAR_WIDTH)
                        .scroller_width(theme::SCROLLBAR_WIDTH)
                        .margin(scrollbar_inset),
                )),
            ]
            .spacing(16)
            .padding(iced::Padding::ZERO.top(20.0).bottom(scrollbar_inset)),
            theme::background(),
        )
        .into()
    }

    fn entry<'a>(&'a self, entry: &'a PluginEntry) -> Element<'a, Message> {
        let selected =
            self.online_selected.is_none() && self.selected.as_ref() == Some(&entry.directory);
        let manifest = entry.manifest.as_ref();
        let mut description = column![
            controls::label(entry.name().into_owned())
                .font(Font {
                    weight: font::Weight::Medium,
                    ..theme::FONT
                })
                .color(if self.enabled(entry) {
                    theme::text_primary()
                } else {
                    theme::text()
                })
        ]
        .spacing(3)
        .width(Fill);
        if let Some(text) = manifest
            .map(|item| localized_text(&item.description, item.default_language.as_deref()))
            .filter(|text| !text.is_empty())
        {
            description = description.push(controls::caption(text));
        }
        if !entry.is_registered() {
            description = description
                .push(controls::caption(i18n!(plugin_load_failed)).color(theme::danger()));
        } else if manifest
            .is_some_and(|item| matches!(self.phases.get(&item.guid), Some(PluginPhase::Failed(_))))
        {
            description = description
                .push(controls::caption(i18n!(plugin_runtime_failed)).color(theme::danger()));
        }
        let select = button(
            row![self.logo(entry, 40), description]
                .spacing(12)
                .align_y(iced::Center),
        )
        .padding(0)
        .width(Fill)
        .on_press(Message::Select(entry.directory.clone()))
        .style(|_, _| button::Style {
            text_color: theme::text_primary(),
            ..button::Style::default()
        });
        let version = manifest
            .filter(|item| !item.version.is_empty())
            .map(|item| format!("v{}", item.version))
            .unwrap_or_default();
        let toggle = controls::toggle(
            self.enabled(entry),
            (!self.busy && entry.is_registered()).then(|| {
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
                    controls::caption(version)
                        .color(theme::text_tertiary())
                        .width(Fill),
                    toggle,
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

    fn configuration_view<'a>(&'a self, entry: &'a PluginEntry) -> Element<'a, Message> {
        let manifest = entry.manifest.as_ref().expect("有效插件声明");
        let saved = self.registry.configuration(&manifest.guid);
        let configuration = self.configurations.get(&entry.directory).unwrap_or(&saved);
        let mut content =
            column![controls::label(i18n!(plugin_configuration)).color(theme::text())]
                .spacing(12)
                .width(Fill);
        let device = self
            .device
            .filter(|device| self.connected.contains(&device.id));
        let buttons = device.map_or_else(Vec::new, |device| device.buttons.to_vec());
        for (index, field) in configuration.fields.iter().enumerate() {
            let path = entry.directory.clone();
            let heading = column![controls::label(
                localized_text(&field.name, manifest.default_language.as_deref()).to_owned()
            )]
            .spacing(4)
            .width(Fill);
            let description =
                localized_text(&field.description, manifest.default_language.as_deref());
            let heading = if description.is_empty() {
                heading
            } else {
                heading.push(controls::caption(description.to_owned()))
            };
            let editor: Element<'a, Message> = match &field.control {
                ConfigControl::Toggle { value } => row![
                    heading,
                    controls::toggle(
                        *value,
                        (!self.busy).then_some(Message::Configure(
                            path,
                            index,
                            ConfigControl::Toggle { value: !value }
                        ))
                    )
                ]
                .spacing(8)
                .align_y(iced::Center)
                .into(),
                ConfigControl::Slider {
                    min,
                    max,
                    step,
                    value,
                    unit,
                } => {
                    let (min, max, step, value, unit) = (*min, *max, *step, *value, unit.clone());
                    column![
                        row![
                            heading,
                            controls::label(format!("{value}{}", unit)).color(theme::blue_text())
                        ]
                        .spacing(8)
                        .align_y(iced::Center),
                        controls::slider(
                            min..=max,
                            value,
                            step,
                            (!self.busy).then_some(move |value| Message::Configure(
                                path.clone(),
                                index,
                                ConfigControl::Slider {
                                    min,
                                    max,
                                    step,
                                    value,
                                    unit: unit.clone()
                                }
                            ))
                        )
                    ]
                    .spacing(10)
                    .into()
                }
                ConfigControl::Button { value } => {
                    let selected = value.as_ref().and_then(|value| {
                        buttons
                            .iter()
                            .find(|button| button.control() == *value)
                            .copied()
                    });
                    let mut field = column![heading].spacing(10);
                    if !self.busy && !buttons.is_empty() {
                        field = field.push(controls::icon_select(
                            &buttons,
                            selected,
                            move |button| {
                                Message::Configure(
                                    path.clone(),
                                    index,
                                    ConfigControl::Button {
                                        value: Some(button.control()),
                                    },
                                )
                            },
                            |button| {
                                controls::Icon::Svg(super::button_mapping::selection::button_icon(
                                    button,
                                ))
                            },
                        ));
                    } else {
                        field = field.push(controls::caption(if device.is_none() {
                            i18n!(connect_to_configure)
                        } else {
                            i18n!(saving)
                        }));
                    }
                    if device.is_some() && value.is_some() && selected.is_none() {
                        field = field.push(
                            controls::caption(i18n!(unsupported_configured_button))
                                .color(theme::warning()),
                        );
                    }
                    field.into()
                }
            };
            content = content.push(editor);
        }
        content.into()
    }

    pub(in crate::ui) fn properties<'a>(
        &'a self,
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
                        .find(|plugin| &plugin.guid == guid)
                        .map(|plugin| (&index.source, plugin))
                })
        });
        if let Some((source, plugin)) = online
            && self.installed(&plugin.guid).is_none()
        {
            return self.online_properties(source, plugin);
        }
        let heading = row![
            controls::label(i18n!(plugin_details))
                .color(theme::text_bright())
                .width(Fill),
            operation_icon(include_bytes!("../../assets/info.svg"), 15, theme::text()),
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
                column![heading, controls::caption(i18n!(select_plugin))].spacing(14),
                Space::new(),
            );
        };
        let manifest = entry.manifest.as_ref();
        let summary = controls::selection_summary(
            self.logo(entry, 42),
            entry.name().into_owned(),
            format!(
                "ID · {}",
                manifest.map_or(i18n!(unreadable), |item| item.id.as_str())
            ),
        );
        let online_metadata = online.or_else(|| {
            if entry.source != PluginSource::Online {
                return None;
            }
            catalog.indexes.iter().find_map(|index| {
                index
                    .plugins
                    .iter()
                    .find(|plugin| manifest.is_some_and(|item| item.guid == plugin.guid))
                    .map(|plugin| (&index.source, plugin))
            })
        });
        let source = match entry.source {
            PluginSource::Offline => i18n!(local),
            PluginSource::Online => online_metadata.map_or(i18n!(online), |(source, _)| {
                if source.is_official() {
                    i18n!(official)
                } else {
                    i18n!(third_party)
                }
            }),
        };
        let author = manifest
            .map(|item| item.author.as_str())
            .filter(|author| !author.is_empty())
            .or_else(|| online_metadata.map(|(_, plugin)| plugin.author.as_str()))
            .filter(|author| !author.is_empty())
            .unwrap_or(i18n!(unspecified));
        let integration = column![
            controls::label(i18n!(integration)).color(theme::text()),
            detail_row(i18n!(source), source.to_owned()),
            detail_row(i18n!(author), author.to_owned()),
            guid_row(manifest.map_or(i18n!(unreadable), |item| item.guid.as_str())),
        ]
        .spacing(10)
        .width(Fill);
        let capabilities = capabilities(manifest);
        let mut state = column![controls::label(i18n!(integration_status)).color(theme::text())]
            .spacing(10)
            .width(Fill);
        if entry.is_registered() {
            let manifest = manifest.expect("有效声明");
            let has_controls = !manifest.buttons.is_empty()
                || !manifest.sticks.is_empty()
                || !manifest.triggers.is_empty();
            let mut hints = Vec::new();
            if has_controls {
                hints.push(i18n!(available_in_mapping));
            }
            if !manifest.themes.is_empty() {
                hints.push(i18n!(available_in_themes));
            }
            hints.push(i18n!(plugin_identity_hint));
            for text in hints {
                state = state.push(
                    row![
                        operation_icon(
                            include_bytes!("../../assets/circle-check.svg"),
                            13,
                            theme::success_outline()
                        ),
                        controls::caption(text)
                    ]
                    .spacing(7)
                    .align_y(iced::Center),
                );
            }
            let status = if !has_controls && !manifest.themes.is_empty() {
                None
            } else if !self.enabled(entry) {
                Some((i18n!(disabled), theme::text()))
            } else {
                match self.phases.get(&manifest.guid) {
                    Some(PluginPhase::Running) => Some((i18n!(running), theme::success_outline())),
                    Some(PluginPhase::Starting) => Some((i18n!(plugin_starting), theme::text())),
                    // 失败原因由下方同一份分级诊断渲染，避免与运行状态重复。
                    Some(PluginPhase::Failed(_)) => None,
                    None => Some((i18n!(waiting_gamepad), theme::text())),
                }
            };
            if let Some((text, color)) = status {
                state = state.push(controls::caption(text).color(color));
            }
        }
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
                DiagnosticLevel::Warning => controls::caption(&diagnostic.message)
                    .color(theme::warning())
                    .into(),
                DiagnosticLevel::Error => row![
                    operation_icon(
                        include_bytes!("../../assets/circle-x.svg"),
                        13,
                        theme::danger()
                    ),
                    controls::caption(&diagnostic.message)
                        .color(theme::danger())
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
            controls::divider(),
            integration,
            controls::divider(),
            capabilities,
            controls::divider(),
            state
        ]
        .spacing(14)
        .width(Fill);
        if entry.is_registered() && manifest.is_some_and(|manifest| manifest.config.is_some()) {
            content = content
                .push(controls::divider())
                .push(self.configuration_view(entry));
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
        let (label, icon, color, action) = if let Some(configuration) = pending {
            (
                i18n!(save_configuration),
                include_bytes!("../../assets/check.svg").as_slice(),
                theme::success_outline(),
                Message::SaveConfiguration(
                    entry.directory.clone(),
                    self.registry
                        .configuration(&manifest.expect("有效插件声明").guid),
                    configuration.clone(),
                ),
            )
        } else {
            (
                i18n!(uninstall_plugin),
                include_bytes!("../../assets/trash.svg").as_slice(),
                theme::warning(),
                Message::Uninstall(entry.directory.clone()),
            )
        };
        let action = controls::button(
            container(
                row![
                    operation_icon(icon, 14, color),
                    controls::label(label).color(color),
                ]
                .spacing(8)
                .align_y(iced::Center),
            )
            .center_x(Fill),
            controls::ButtonTone::Standard,
        )
        .width(Fill)
        .height(40)
        .padding([10, 0])
        .on_press_maybe((!self.busy).then_some(action))
        .style(move |_, status| button::Style {
            background: Some(
                if status == button::Status::Hovered {
                    theme::control_hover()
                } else {
                    theme::control()
                }
                .into(),
            ),
            text_color: color,
            border: Border {
                radius: 6.0.into(),
                width: 1.0,
                color,
            },
            ..button::Style::default()
        });
        let mut footer = column![controls::caption(i18n!(uninstall_hint)).width(Fill), action]
            .spacing(16)
            .width(Fill);
        if let Some((_, plugin)) = online
            && self.has_update(plugin)
        {
            footer = footer.push(
                controls::button(
                    container(controls::label(i18n!(update_version, plugin.version)))
                        .center_x(Fill),
                    controls::ButtonTone::Success,
                )
                .width(Fill)
                .height(40)
                .on_press_maybe((!self.busy).then(|| Message::Download(plugin.clone()))),
            );
        }
        controls::property_panel(content, footer)
    }
}

fn plugin_logo(
    handle: Option<&image::Handle>,
    size: u32,
    color: iced::Color,
) -> Element<'static, Message> {
    if let Some(handle) = handle {
        image(handle.clone())
            .width(size)
            .height(size)
            .content_fit(iced::ContentFit::Contain)
            .into()
    } else {
        svg(svg::Handle::from_memory(include_bytes!(
            "../../assets/plugin.svg"
        )))
        .width(size)
        .height(size)
        .content_fit(iced::ContentFit::Contain)
        .style(move |_, _| svg::Style { color: Some(color) })
        .into()
    }
}

fn capabilities(manifest: Option<&padnorm_plugin_api::Manifest>) -> Element<'_, Message> {
    let mut capabilities = column![controls::label(i18n!(capabilities)).color(theme::text())]
        .spacing(10)
        .width(Fill);
    if let Some(manifest) = manifest {
        for (name, items) in [
            (i18n!(buttons), &manifest.buttons),
            (i18n!(stick), &manifest.sticks),
            (i18n!(trigger), &manifest.triggers),
        ] {
            for item in items {
                capabilities = capabilities.push(detail_row(
                    name,
                    localized_text(&item.name, manifest.default_language.as_deref()).to_owned(),
                ));
            }
        }
        for item in &manifest.themes {
            capabilities = capabilities.push(detail_row(
                i18n!(color_theme),
                localized_text(&item.name, manifest.default_language.as_deref()).to_owned(),
            ));
        }
        if manifest.buttons.is_empty()
            && manifest.sticks.is_empty()
            && manifest.triggers.is_empty()
            && manifest.themes.is_empty()
        {
            capabilities = capabilities.push(controls::caption(i18n!(no_extra_controls)));
        }
    } else {
        capabilities = capabilities.push(controls::caption(i18n!(unreadable_capabilities)));
    }
    capabilities.into()
}

fn search_input(
    value: &str,
    width: f32,
    on_input: fn(String) -> Message,
) -> iced::widget::TextInput<'_, Message> {
    controls::input(i18n!(search_plugins), value)
        .width((width - 24.0).min(384.0))
        .size(12)
        .line_height(Pixels(17.0))
        .padding([6.5, 12.0])
        .on_input(on_input)
        .style(|theme, status| {
            let mut style = controls::input_style(theme, status);
            style.background = crate::ui::theme::panel().into();
            style.placeholder = crate::ui::theme::text_tertiary();
            style
        })
}

fn matches_search(name: &str, id: Option<&str>, query: &str) -> bool {
    query.is_empty()
        || name.to_lowercase().contains(query)
        || id.is_some_and(|id| id.to_lowercase().contains(query))
}

fn guid_row(guid: &str) -> Element<'static, Message> {
    // 在第三个连字符后固定分行，避免不同字符宽度和断词规则改变 GUID 分组。
    let value = guid.match_indices('-').nth(2).map_or_else(
        || guid.to_owned(),
        |(index, _)| format!("{}\n{}", &guid[..=index], &guid[index + 1..]),
    );
    detail_row("GUID", value)
}

fn detail_row<'a>(name: &'a str, value: String) -> Element<'a, Message> {
    row![
        controls::caption(name),
        controls::caption(value)
            .color(theme::text_primary())
            .width(Fill)
            .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
            .align_x(iced::alignment::Horizontal::Right)
    ]
    .spacing(8)
    .width(Fill)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_refresh_discards_drafts_when_configuration_baseline_changes() {
        let root =
            std::env::temp_dir().join(format!("padnorm-plugin-drafts-{}", std::process::id()));
        let directory = root.join("online/example");
        std::fs::create_dir_all(&directory).unwrap();
        let manifest = "id: example\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 示例}\nconfig: config.yaml\n";
        let original = "fields: [{id: strength, name: {en: 强度}, type: slider, min: 0, max: 100, step: 1, value: 5}]\n";
        std::fs::write(directory.join("manifest.yaml"), manifest).unwrap();
        std::fs::write(directory.join("config.yaml"), original).unwrap();
        let (commands, _receiver) = mpsc::channel();
        let mut page = Page::new(commands, Wake::new().unwrap());
        page.refresh_registry(Arc::new(Registry::load(&root).unwrap()));
        let edit = || {
            Message::Configure(
                directory.clone(),
                0,
                ConfigControl::Slider {
                    min: 0.0,
                    max: 100.0,
                    step: 1.0,
                    value: 40.0,
                    unit: String::new(),
                },
            )
        };
        let _ = page.update(edit());
        page.refresh_registry(Arc::new(Registry::load(&root).unwrap()));
        assert!(page.configurations.contains_key(&directory));

        // 偏好和展示版本变化不修改配置基线，未保存的编辑仍然有效。
        std::fs::write(
            directory.join("manifest.yaml"),
            format!("{manifest}version: '0.2.0'\n"),
        )
        .unwrap();
        let mut registry = Registry::load(&root).unwrap();
        registry
            .preferences
            .entry("019b6bae-8fc4-49c9-aef2-2e392d022e7e".into())
            .or_default()
            .enabled = false;
        page.refresh_registry(Arc::new(registry));
        assert!(page.configurations.contains_key(&directory));

        // 更新改变当前值、范围、类型或新增字段时，不能用旧草稿覆盖新声明。
        for updated in [
            original.replace("value: 5", "value: 10"),
            original.replace("max: 100", "max: 10"),
            "fields: [{id: strength, name: {en: 强度}, type: toggle, value: true}]\n".into(),
            "fields: [{id: strength, name: {en: 强度}, type: slider, min: 0, max: 100, step: 1, value: 5}, {id: enabled, name: {en: 启用}, type: toggle, value: true}]\n".into(),
        ] {
            std::fs::write(directory.join("config.yaml"), original).unwrap();
            page.refresh_registry(Arc::new(Registry::load(&root).unwrap()));
            let _ = page.update(edit());
            std::fs::write(directory.join("config.yaml"), updated).unwrap();
            page.refresh_registry(Arc::new(Registry::load(&root).unwrap()));
            assert!(page.configurations.is_empty());
        }
        // 配置路径或目录中插件身份变化时，即使字段相同也不能沿用草稿。
        for updated in [
            manifest.replace("config.yaml", "options.yaml"),
            manifest.replace(
                "019b6bae-8fc4-49c9-aef2-2e392d022e7e",
                "00000000-0000-4000-8000-000000000001",
            ),
        ] {
            std::fs::write(directory.join("manifest.yaml"), manifest).unwrap();
            std::fs::write(directory.join("config.yaml"), original).unwrap();
            page.refresh_registry(Arc::new(Registry::load(&root).unwrap()));
            let _ = page.update(edit());
            std::fs::write(directory.join("options.yaml"), original).unwrap();
            std::fs::write(directory.join("manifest.yaml"), updated).unwrap();
            page.refresh_registry(Arc::new(Registry::load(&root).unwrap()));
            assert!(page.configurations.is_empty());
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
