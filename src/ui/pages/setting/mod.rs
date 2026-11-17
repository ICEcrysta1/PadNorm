//! 在线仓库、持久映射与界面语言设置；编辑草稿，保存后应用，文件和网络操作交给后台任务。

use crate::{
    plugins::repository::{Catalog, Source, Sources, Update},
    settings::{Language, Settings},
    ui::{controls, theme},
};
use controls::operation_icon;
use iced::futures::SinkExt;
use iced::widget::{Column, Space, column, container, row, scrollable};
use iced::{Border, Color, Element, Fill, Font, Padding, Pixels, Subscription, Task, font};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy)]
enum Work {
    Save,
    Reload,
}

#[derive(Clone, PartialEq)]
struct ThemeChoice {
    selection: Option<padnorm_plugin_api::ControlId>,
    name: String,
}

impl std::fmt::Display for ThemeChoice {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.name)
    }
}

#[derive(Clone)]
pub(in crate::ui) struct Page {
    path: PathBuf,
    saved: Sources,
    draft: Sources,
    saved_language: Language,
    draft_language: Language,
    saved_theme: Option<padnorm_plugin_api::ControlId>,
    draft_theme: Option<padnorm_plugin_api::ControlId>,
    theme_request: u64,
    saved_restore_mapping: bool,
    draft_restore_mapping: bool,
    saved_mappings: BTreeMap<String, String>,
    draft_mappings: BTreeMap<String, String>,
    address: String,
    catalog: Catalog,
    work: Option<Work>,
    refreshing: bool,
    error: Option<String>,
}

#[derive(Clone, Debug)]
pub(in crate::ui) enum Message {
    Address(String),
    Add,
    Remove(String),
    Toggle(String, bool),
    Language(Language),
    Theme(Option<padnorm_plugin_api::ControlId>),
    ThemeLoaded(
        u64,
        Result<(Option<padnorm_plugin_api::ControlId>, Box<theme::Palette>), String>,
    ),
    RestoreMapping(bool),
    RemoveMapping(String),
    Save,
    Reload,
    Defaults,
    Saved(Result<(Settings, Box<theme::Palette>), String>),
    Reloaded(Result<(Settings, Box<theme::Palette>), String>),
    MappingsLoaded(
        BTreeMap<String, String>,
        Result<BTreeMap<String, String>, String>,
    ),
    Refreshed(Sources, Result<Catalog, String>),
    CatalogUpdated(Sources, Update),
    Tick,
}

impl Page {
    pub(in crate::ui) fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    pub(in crate::ui) fn refreshing(&self) -> bool {
        self.refreshing
    }

    pub(in crate::ui) fn new(
        path: PathBuf,
        sources: Sources,
        restore_mapping: bool,
        selected_theme: Option<padnorm_plugin_api::ControlId>,
    ) -> Self {
        Self {
            path,
            saved: sources.clone(),
            draft: sources,
            saved_language: crate::i18n::language(),
            draft_language: crate::i18n::language(),
            saved_theme: selected_theme.clone(),
            draft_theme: selected_theme,
            theme_request: 0,
            saved_restore_mapping: restore_mapping,
            draft_restore_mapping: restore_mapping,
            saved_mappings: BTreeMap::new(),
            draft_mappings: BTreeMap::new(),
            address: String::new(),
            catalog: Catalog::default(),
            work: None,
            refreshing: false,
            error: None,
        }
    }

    pub(in crate::ui) fn load_theme(&mut self) -> Task<Message> {
        self.theme_request += 1;
        let request = self.theme_request;
        if !theme::available(self.saved_theme.as_ref()) {
            self.saved_theme = None;
            theme::apply(theme::Palette::default());
        }
        if !theme::available(self.draft_theme.as_ref()) {
            self.draft_theme = None;
        }
        let path = self.path.clone();
        Task::perform(
            async move {
                let result = tokio::task::spawn_blocking(move || {
                    let settings =
                        Settings::reconcile_theme_at(&path).map_err(|error| error.to_string())?;
                    let palette = theme::load(settings.theme.as_ref(), settings.language)
                        .map_err(|error| error.to_string())?;
                    Ok((settings.theme, Box::new(palette)))
                })
                .await
                .map_err(|error| error.to_string())
                .and_then(|result| result);
                (request, result)
            },
            |(request, result)| Message::ThemeLoaded(request, result),
        )
    }

    pub(in crate::ui) fn enter(&mut self) -> Task<Message> {
        let catalog = if self.catalog.indexes.is_empty() {
            self.refresh()
        } else {
            Task::none()
        };
        Task::batch([catalog, self.load_mappings()])
    }

    pub(in crate::ui) fn status(&self, status: &crate::devices::Status) -> Task<Message> {
        if self.work.is_none() && self.saved_mappings != status.remembered_devices {
            self.load_mappings()
        } else {
            Task::none()
        }
    }

    fn load_mappings(&self) -> Task<Message> {
        let path = self.path.clone();
        let baseline = self.saved_mappings.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    Settings::current_at(&path)
                        .map(|settings| settings.controller_state.remembered_devices())
                        .map_err(|error| error.to_string())
                })
                .await
                .map_err(|error| error.to_string())?
            },
            move |result| Message::MappingsLoaded(baseline.clone(), result),
        )
    }

    pub(in crate::ui) fn subscription(&self) -> Subscription<Message> {
        iced::time::every(Duration::from_secs(60)).map(|_| Message::Tick)
    }

    pub(in crate::ui) fn refresh(&mut self) -> Task<Message> {
        if self.refreshing {
            return Task::none();
        }
        self.refreshing = true;
        let sources = self.saved.clone();
        let mut catalog = self.catalog.clone();
        Task::run(
            iced::stream::channel(16, async move |mut output| {
                let request = sources.list();
                let (progress, mut updates) = tokio::sync::mpsc::channel(16);
                let work = tokio::task::spawn_blocking(move || {
                    catalog.refresh(&request, |update| {
                        let _ = progress.blocking_send(update);
                    });
                    catalog
                });
                while let Some(update) = updates.recv().await {
                    let _ = output
                        .send(Message::CatalogUpdated(sources.clone(), update))
                        .await;
                }
                // 完成消息沿同一条消息流发送，避免覆盖尚未应用的增量。
                let result = work.await.map_err(|error| error.to_string());
                let _ = output.send(Message::Refreshed(sources, result)).await;
            }),
            std::convert::identity,
        )
    }

    pub(in crate::ui) fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ThemeLoaded(request, result) => {
                if request == self.theme_request && self.work.is_none() {
                    match result {
                        Ok((selection, palette)) => {
                            if !theme::available(selection.as_ref()) {
                                return self.load_theme();
                            }
                            if self.draft_theme == self.saved_theme {
                                self.draft_theme = selection.clone();
                            }
                            self.saved_theme = selection;
                            theme::apply(*palette);
                        }
                        Err(error) => {
                            theme::apply(theme::Palette::default());
                            self.error = Some(error);
                        }
                    }
                }
                return Task::none();
            }
            Message::Tick => return Task::none(),
            Message::MappingsLoaded(baseline, result) => {
                if self.work.is_some() || baseline != self.saved_mappings {
                    return Task::none();
                }
                match result {
                    Ok(mappings) => {
                        let removed: BTreeSet<_> = self
                            .saved_mappings
                            .keys()
                            .filter(|id| !self.draft_mappings.contains_key(*id))
                            .cloned()
                            .collect();
                        self.saved_mappings = mappings.clone();
                        self.draft_mappings = mappings;
                        self.draft_mappings.retain(|id, _| !removed.contains(id));
                    }
                    Err(error) => self.error = Some(error),
                }
                return Task::none();
            }
            Message::Refreshed(sources, result) => {
                self.refreshing = false;
                // 保存或重新加载可能先于旧请求完成，只接收当前已应用源的结果。
                if sources != self.saved {
                    return self.refresh();
                }
                match result {
                    Ok(catalog) => self.catalog = catalog,
                    Err(error) => self.error = Some(error),
                }
                return Task::none();
            }
            Message::CatalogUpdated(sources, update) => {
                if sources == self.saved {
                    self.catalog.update(update);
                    let order = self.saved.list();
                    self.catalog.indexes.sort_by_key(|index| {
                        order.iter().position(|source| source == &index.source)
                    });
                }
                return Task::none();
            }
            Message::Saved(result) | Message::Reloaded(result) => {
                self.work = None;
                match result {
                    Ok((settings, palette)) => {
                        self.theme_request += 1;
                        let sources = settings.repositories;
                        let language = settings.language;
                        let restore_mapping = settings.restore_mapping;
                        let sources_changed = sources != self.saved;
                        self.saved = sources.clone();
                        self.draft = sources;
                        self.saved_language = language;
                        self.draft_language = language;
                        self.saved_theme = settings.theme.clone();
                        self.draft_theme = settings.theme;
                        self.saved_restore_mapping = restore_mapping;
                        self.draft_restore_mapping = restore_mapping;
                        self.saved_mappings = settings.controller_state.remembered_devices();
                        self.draft_mappings = self.saved_mappings.clone();
                        crate::i18n::set_language(language);
                        let available = theme::available(self.saved_theme.as_ref());
                        if available {
                            theme::apply(*palette);
                        }
                        self.address.clear();
                        self.error = None;
                        let load_theme = if available {
                            Task::none()
                        } else {
                            self.load_theme()
                        };
                        if sources_changed {
                            self.catalog.indexes.retain(|index| {
                                self.saved.list().contains(&index.source) && index.source.enabled
                            });
                            return Task::batch([self.refresh(), load_theme]);
                        }
                        return load_theme;
                    }
                    Err(error) => self.error = Some(error),
                }
                return Task::none();
            }
            _ if self.work.is_some() => return Task::none(),
            Message::Address(value) => {
                self.address = value;
                self.error = None;
            }
            Message::Add => match self.draft.add(&self.address) {
                Ok(()) => {
                    self.address.clear();
                    self.error = None;
                }
                Err(error) => self.error = Some(error.to_string()),
            },
            Message::Remove(url) => {
                self.error = self.draft.remove(&url).err().map(|error| error.to_string());
            }
            Message::Toggle(url, enabled) => {
                self.error = self
                    .draft
                    .set_enabled(&url, enabled)
                    .err()
                    .map(|error| error.to_string());
            }
            Message::Defaults => {
                self.draft = Sources::default();
                self.draft_language = Language::default();
                self.draft_theme = None;
                self.draft_restore_mapping = true;
                self.draft_mappings = self.saved_mappings.clone();
                self.address.clear();
                self.error = None;
            }
            Message::Language(language) => {
                self.draft_language = language;
                self.error = None;
            }
            Message::Theme(selection) => {
                self.draft_theme = selection.filter(|selection| theme::available(Some(selection)));
                self.error = None;
            }
            Message::RestoreMapping(enabled) => {
                self.draft_restore_mapping = enabled;
                self.error = None;
            }
            Message::RemoveMapping(id) => {
                self.draft_mappings.remove(&id);
                self.error = None;
            }
            Message::Save => {
                self.theme_request += 1;
                self.work = Some(Work::Save);
                self.error = None;
                let path = self.path.clone();
                let sources = self.draft.clone();
                let language = self.draft_language;
                let selected_theme = self.draft_theme.clone();
                let restore_mapping = self.draft_restore_mapping;
                let removed_mappings: BTreeSet<_> = self
                    .saved_mappings
                    .keys()
                    .filter(|id| !self.draft_mappings.contains_key(*id))
                    .cloned()
                    .collect();
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let palette = theme::load(selected_theme.as_ref(), language)
                                .map_err(|error| error.to_string())?;
                            Settings::save_preferences_at(
                                &path,
                                &sources,
                                language,
                                selected_theme,
                                restore_mapping,
                                &removed_mappings,
                            )
                            .map(|settings| {
                                let palette = if settings.theme.is_none() {
                                    theme::Palette::default()
                                } else {
                                    palette
                                };
                                (settings, Box::new(palette))
                            })
                            .map_err(|error| error.to_string())
                        })
                        .await
                        .map_err(|error| error.to_string())?
                    },
                    Message::Saved,
                );
            }
            Message::Reload => {
                self.theme_request += 1;
                self.work = Some(Work::Reload);
                self.error = None;
                let path = self.path.clone();
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let settings = Settings::reconcile_theme_at(&path)
                                .map_err(|error| error.to_string())?;
                            let palette = theme::load(settings.theme.as_ref(), settings.language)
                                .map_err(|error| error.to_string())?;
                            Ok((settings, Box::new(palette)))
                        })
                        .await
                        .map_err(|error| error.to_string())?
                    },
                    Message::Reloaded,
                );
            }
        }
        Task::none()
    }

    pub(in crate::ui) fn view(&self) -> Element<'_, Message> {
        let editable = self.work.is_none();
        let title = column![
            controls::caption(i18n!(settings_breadcrumb)),
            controls::label(i18n!(settings))
                .font(Font {
                    weight: font::Weight::Semibold,
                    ..theme::FONT
                })
                .size(24)
                .line_height(Pixels(35.0))
                .color(theme::text_bright()),
            controls::caption(i18n!(settings_hint)),
        ]
        .spacing(5);
        let header = row![
            title.width(Fill),
            controls::button(
                row![
                    operation_icon(
                        include_bytes!("../../assets/rotate-ccw.svg"),
                        14,
                        theme::text_primary()
                    ),
                    controls::label(i18n!(reload))
                ]
                .spacing(7)
                .align_y(iced::Center),
                controls::ButtonTone::Standard,
            )
            .height(38)
            .on_press_maybe(editable.then_some(Message::Reload)),
            controls::button(
                row![
                    operation_icon(
                        include_bytes!("../../assets/check.svg"),
                        14,
                        theme::success_foreground()
                    ),
                    controls::label(i18n!(save_apply)).color_maybe(None::<Color>)
                ]
                .spacing(7)
                .align_y(iced::Center),
                controls::ButtonTone::Success,
            )
            .height(38)
            .on_press_maybe(editable.then_some(Message::Save)),
        ]
        .spacing(8)
        .align_y(iced::Center);
        let (status, color) = match self.work {
            Some(Work::Save) => (i18n!(status_saving), theme::warning()),
            Some(Work::Reload) => (i18n!(status_reloading), theme::warning()),
            None if self.draft != self.saved
                || self.draft_language != self.saved_language
                || self.draft_theme != self.saved_theme
                || self.draft_restore_mapping != self.saved_restore_mapping
                || self.draft_mappings != self.saved_mappings =>
            {
                (i18n!(status_dirty), theme::warning())
            }
            None if self.error.is_some() => (i18n!(status_failed), theme::danger()),
            None if self.refreshing => (i18n!(status_loading_sources), theme::curve()),
            None => (i18n!(status_synced), theme::success_outline()),
        };
        let status = container(
            row![
                row![
                    operation_icon(
                        include_bytes!("../../assets/layers.svg"),
                        14,
                        theme::curve()
                    ),
                    controls::label(i18n!(global_configuration)).color(theme::text_bright())
                ]
                .spacing(9)
                .align_y(iced::Center)
                .width(Fill),
                controls::caption(status).color(color),
                controls::button(
                    controls::caption(i18n!(defaults)),
                    controls::ButtonTone::Text
                )
                .on_press_maybe(editable.then_some(Message::Defaults)),
            ]
            .spacing(10)
            .align_y(iced::Center),
        )
        .padding(12)
        .style(|_| container::Style {
            background: Some(theme::control().into()),
            border: Border {
                radius: 6.0.into(),
                ..Border::default()
            },
            ..container::Style::default()
        });
        let mut list = Column::new().width(Fill).push(
            container(controls::caption(i18n!(online_repositories))).padding(Padding {
                bottom: 10.0,
                ..Padding::ZERO
            }),
        );
        for source in self.draft.list() {
            list = list.push(self.source_row(source)).push(controls::divider());
        }
        let input = controls::input("https://example.com/online_repo.yaml", &self.address)
            .width(340)
            .size(12)
            .line_height(Pixels(17.0))
            .padding([6.5, 12.0])
            .on_input_maybe(editable.then_some(Message::Address))
            .on_submit_maybe(editable.then_some(Message::Add))
            .style(|theme, status| {
                let mut style = controls::input_style(theme, status);
                style.background = crate::ui::theme::panel().into();
                style.placeholder = crate::ui::theme::text_tertiary();
                style
            });
        let add = row![
            column![
                controls::label(i18n!(add_repository)).line_height(Pixels(19.0)),
                controls::caption(i18n!(repository_address_hint)).line_height(Pixels(16.0)),
            ]
            .spacing(3)
            .width(Fill),
            row![
                input,
                controls::button(
                    column![
                        container(
                            row![
                                // 偶数图标槽让13px SVG落在整像素上，避免30px按钮中半像素采样丢线。
                                container(operation_icon(
                                    include_bytes!("../../assets/plus.svg"),
                                    13,
                                    theme::success_foreground()
                                ))
                                .width(14)
                                .height(14),
                                controls::caption(i18n!(add)).color_maybe(None::<Color>)
                            ]
                            .spacing(6)
                            .align_y(iced::Center)
                        )
                        .padding([0, 14]),
                        // 零高占位保留100px最小宽度，文字行仍可按内容撑宽。
                        Space::new().width(100),
                    ]
                    .align_x(iced::Center),
                    controls::ButtonTone::Success,
                )
                .height(30)
                .padding([6.5, 0.0])
                .on_press_maybe(editable.then_some(Message::Add)),
            ]
            .spacing(8)
            .align_y(iced::Center),
        ]
        .spacing(12)
        .align_y(iced::Center);
        list = list.push(container(add).padding(12)).push(
            container(
                row![
                    operation_icon(
                        include_bytes!("../../assets/shield-alert.svg"),
                        13,
                        theme::warning()
                    ),
                    controls::caption(i18n!(repository_warning)).width(Fill),
                ]
                .spacing(8)
                .align_y(iced::Center),
            )
            .padding(Padding {
                top: 10.0,
                right: 12.0,
                bottom: 4.0,
                left: 12.0,
            }),
        );
        let mut languages = [
            Language::ZhHans,
            Language::ZhHant,
            Language::En,
            Language::Ja,
            Language::Ko,
            Language::Fr,
            Language::De,
        ];
        // 直接使用配置中的语言代码作为排序键，保持本地语言名称的显示方式。
        languages.sort_by_cached_key(|language| {
            serde_json::to_string(language).expect("语言代码必须可序列化")
        });
        let mut mapping = column![
            container(controls::caption(i18n!(persistent_mapping))).padding(Padding {
                bottom: 10.0,
                ..Padding::ZERO
            }),
            container(
                row![
                    column![
                        controls::label(i18n!(restore_mapping)).line_height(Pixels(19.0)),
                        controls::caption(i18n!(restore_mapping_hint)).line_height(Pixels(16.0)),
                    ]
                    .spacing(3)
                    .width(Fill),
                    controls::toggle(
                        self.draft_restore_mapping,
                        editable.then_some(Message::RestoreMapping(!self.draft_restore_mapping))
                    ),
                ]
                .spacing(12)
                .align_y(iced::Center),
            )
            .padding(12),
            controls::divider(),
        ];
        for (id, name) in &self.draft_mappings {
            mapping = mapping
                .push(
                    container(
                        row![
                            controls::label(name.clone())
                                .line_height(Pixels(19.0))
                                .width(Fill),
                            controls::button(
                                container(operation_icon(
                                    include_bytes!("../../assets/trash.svg"),
                                    13,
                                    theme::text()
                                ))
                                .center(30),
                                controls::ButtonTone::Outline,
                            )
                            .width(30)
                            .height(30)
                            .padding(0)
                            .on_press_maybe(editable.then(|| Message::RemoveMapping(id.clone()))),
                        ]
                        .spacing(12)
                        .align_y(iced::Center),
                    )
                    .padding(12),
                )
                .push(controls::divider());
        }
        if self.draft_mappings.is_empty() {
            mapping = mapping
                .push(container(controls::caption(i18n!(no_remembered_devices))).padding(12));
        }
        mapping =
            mapping.push(container(controls::caption(i18n!(remembered_devices_hint))).padding(12));
        let mut themes = vec![ThemeChoice {
            selection: None,
            name: i18n!(default_theme).to_owned(),
        }];
        if let Ok(registry) = crate::plugins::registry() {
            themes.extend(registry.themes().map(|(manifest, item)| {
                ThemeChoice {
                    selection: Some(padnorm_plugin_api::ControlId {
                        plugin: manifest.guid.clone(),
                        id: item.id.clone(),
                    }),
                    name: crate::plugins::localized_text(
                        &item.name,
                        manifest.default_language.as_deref(),
                    )
                    .to_owned(),
                }
            }));
        }
        // 默认配色固定在首位，其余配色按当前显示名称排序，忽略大小写。
        themes[1..].sort_by_cached_key(|theme| theme.name.to_lowercase());
        let selected_theme = themes
            .iter()
            .find(|theme| theme.selection == self.draft_theme)
            .cloned();
        let other = column![
            container(controls::caption(i18n!(settings_other))).padding(Padding {
                bottom: 10.0,
                ..Padding::ZERO
            }),
            container(
                row![
                    column![
                        controls::label(i18n!(interface_language)).line_height(Pixels(19.0)),
                        controls::caption(i18n!(interface_language_hint)).line_height(Pixels(16.0)),
                    ]
                    .spacing(3)
                    .width(Fill),
                    container(controls::settings_select(
                        &languages,
                        Some(self.draft_language),
                        editable.then_some(Message::Language),
                        7,
                        (theme::CAPTION_SIZE, 16.0),
                    ))
                    .width(200),
                ]
                .spacing(12)
                .align_y(iced::Center),
            )
            .padding(12),
            controls::divider(),
            container(
                row![
                    column![
                        controls::label(i18n!(color_theme)).line_height(Pixels(19.0)),
                        controls::caption(i18n!(color_theme_hint)).line_height(Pixels(16.0)),
                    ]
                    .spacing(3)
                    .width(Fill),
                    container(controls::settings_select(
                        &themes,
                        selected_theme,
                        editable.then_some(|theme: ThemeChoice| Message::Theme(theme.selection)),
                        7,
                        (theme::CAPTION_SIZE, 16.0),
                    ))
                    .width(200),
                ]
                .spacing(12)
                .align_y(iced::Center),
            )
            .padding(12),
        ];
        let list = column![list, mapping, other].spacing(20);
        let mut content = column![header, status].spacing(16);
        if let Some(error) = &self.error {
            content = content.push(controls::caption(error).color(theme::danger()));
        }
        let scrollbar_inset = theme::PANEL_RADIUS - theme::SCROLLBAR_WIDTH / 2.0;
        let scrollbar_space = theme::SCROLLBAR_WIDTH + 2.0 * scrollbar_inset;
        controls::panel(
            column![
                container(content).padding([0, 20]),
                scrollable(container(list).width(Fill).padding(Padding {
                    top: 0.0,
                    right: scrollbar_space,
                    bottom: 20.0 - scrollbar_inset,
                    left: 20.0,
                }))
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
            .padding(Padding::ZERO.top(20.0).bottom(scrollbar_inset)),
            theme::background(),
        )
        .into()
    }

    fn source_row(&self, source: Source) -> Element<'_, Message> {
        let editable = self.work.is_none();
        let official = source.is_official();
        let index = self
            .catalog
            .indexes
            .iter()
            .find(|index| index.source == source);
        let applied = self.saved.list().contains(&source);
        let detail = if !applied {
            i18n!(pending_apply).to_owned()
        } else if !source.enabled {
            i18n!(disabled).to_owned()
        } else if let Some(index) = index {
            if index.error.is_some() {
                if index.fetched_at.is_some() {
                    i18n!(previous_plugin_count, index.plugins.len())
                } else {
                    i18n!(fetch_failed).to_owned()
                }
            } else if official {
                i18n!(plugin_count, index.plugins.len())
            } else {
                i18n!(index_updated, elapsed(index.fetched_at))
            }
        } else if self.refreshing {
            i18n!(reading).to_owned()
        } else {
            i18n!(unread).to_owned()
        };
        let name = if official {
            i18n!(official_repository).to_owned()
        } else {
            source
                .url
                .parse::<ureq::http::Uri>()
                .ok()
                .and_then(|uri| uri.host().map(str::to_owned))
                .unwrap_or_else(|| i18n!(third_party_repository).into())
        };
        let mut description = column![
            controls::label(name).line_height(Pixels(19.0)),
            controls::caption(format!("{} · {detail}", source.url)).line_height(Pixels(16.0)),
        ]
        .spacing(3)
        .width(Fill);
        if applied
            && source.enabled
            && let Some(error) = index.and_then(|index| index.error.as_ref())
        {
            description = description.push(controls::caption(error).color(theme::danger()));
        }
        let actions: Element<'_, Message> = if official {
            container(
                row![
                    operation_icon(
                        include_bytes!("../../assets/shield-check.svg"),
                        12,
                        theme::blue_text()
                    ),
                    controls::caption(i18n!(official)).color(theme::blue_text()),
                ]
                .spacing(6)
                .align_y(iced::Center),
            )
            .width(100)
            .height(30)
            .padding([5, 9])
            .align_x(iced::Center)
            .align_y(iced::Center)
            .style(|_| container::Style {
                background: Some(theme::accent_background().into()),
                border: Border {
                    radius: 6.0.into(),
                    ..Border::default()
                },
                ..container::Style::default()
            })
            .into()
        } else {
            row![
                controls::toggle(
                    source.enabled,
                    editable.then(|| Message::Toggle(source.url.clone(), !source.enabled))
                ),
                Space::new().width(Fill),
                controls::button(
                    container(operation_icon(
                        include_bytes!("../../assets/trash.svg"),
                        13,
                        theme::text()
                    ))
                    .center(30),
                    controls::ButtonTone::Outline
                )
                .width(30)
                .height(30)
                .padding(0)
                .on_press_maybe(editable.then(|| Message::Remove(source.url.clone()))),
            ]
            .width(100)
            .align_y(iced::Center)
            .into()
        };
        container(row![description, actions].spacing(12).align_y(iced::Center))
            .padding(12)
            .into()
    }
}

fn elapsed(fetched_at: Option<u64>) -> String {
    let age = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        .saturating_sub(fetched_at.unwrap_or_default());
    match age {
        0..60 => i18n!(just_now).to_owned(),
        60..3600 => i18n!(minutes_ago, age / 60),
        3600..86400 => i18n!(hours_ago, age / 3600),
        _ => i18n!(days_ago, age / 86400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::repository::Index;

    fn preferences(sources: Sources, language: Language, restore_mapping: bool) -> Settings {
        let mut settings =
            Settings::parse("debug: false\ndevices:\n  dualsense_edge: {}\n").unwrap();
        settings.repositories = sources;
        settings.language = language;
        settings.restore_mapping = restore_mapping;
        settings
    }

    #[test]
    fn completed_preferences_reject_theme_loads_started_while_working() {
        use std::os::windows::process::CommandExt;
        const ISOLATED: &str = "PADNORM_TEST_THEME_SAVE_RACE";
        if std::env::var_os(ISOLATED).is_none() {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "ui::pages::setting::tests::completed_preferences_reject_theme_loads_started_while_working", "--nocapture"])
                .env(ISOLATED, "1")
                .creation_flags(0x08000000)
                .status()
                .unwrap();
            assert!(status.success());
            return;
        }
        let root =
            std::env::temp_dir().join(format!("padnorm-theme-save-race-{}", std::process::id()));
        let directory = root.join("offline/colors");
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join("manifest.yaml"), "id: colors\nguid: 4d6a812c-2fc9-48e5-9084-7288db269218\nname: {en: Colors}\nfiles: [main.lua]\nthemes: [{id: a, name: {en: A}}, {id: b, name: {en: B}}]\n").unwrap();
        std::fs::write(directory.join("main.lua"), "return {}").unwrap();
        let registry = crate::plugins::Registry::load(&root).unwrap();
        let selections: Vec<_> = registry
            .themes()
            .map(|(manifest, theme)| padnorm_plugin_api::ControlId {
                plugin: manifest.guid.clone(),
                id: theme.id.clone(),
            })
            .collect();
        assert_eq!(selections.len(), 2);
        crate::plugins::publish(registry).unwrap();
        for reload in [false, true] {
            let mut page = Page::new(
                root.join("settings.yaml"),
                Sources::default(),
                true,
                Some(selections[0].clone()),
            );
            drop(page.update(Message::Theme(Some(selections[1].clone()))));
            drop(page.update(if reload {
                Message::Reload
            } else {
                Message::Save
            }));
            // 插件操作在保存期间完成，启动仍持有主题 A 的加载请求。
            drop(page.load_theme());
            let request = page.theme_request;
            let mut applied = preferences(page.saved.clone(), page.saved_language, true);
            applied.theme = Some(selections[1].clone());
            let result = Ok((applied, Default::default()));
            drop(page.update(if reload {
                Message::Reloaded(result)
            } else {
                Message::Saved(result)
            }));
            // 成功结果与错误结果都不能覆盖刚应用的主题 B 或其状态。
            for result in [
                Ok((Some(selections[0].clone()), Default::default())),
                Err("旧请求错误".into()),
            ] {
                assert_eq!(
                    page.update(Message::ThemeLoaded(request, result)).units(),
                    0
                );
                assert_eq!(page.saved_theme, Some(selections[1].clone()));
                assert_eq!(page.draft_theme, page.saved_theme);
                assert!(page.work.is_none());
                assert!(page.error.is_none());
            }
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn mapping_removals_survive_late_reads_and_failed_saves() {
        let mut page = Page::new(
            PathBuf::from("unused/settings.yaml"),
            Sources::default(),
            true,
            None,
        );
        let original = BTreeMap::from([
            ("offline".into(), "DualSense Edge".into()),
            ("other".into(), "Xbox 360".into()),
        ]);
        drop(page.update(Message::MappingsLoaded(
            BTreeMap::new(),
            Ok(original.clone()),
        )));
        drop(page.update(Message::RemoveMapping("offline".into())));
        let mut latest = original.clone();
        latest.insert("new".into(), "DualSense".into());
        drop(page.update(Message::MappingsLoaded(original, Ok(latest.clone()))));
        assert!(!page.draft_mappings.contains_key("offline"));
        assert!(page.draft_mappings.contains_key("new"));
        drop(page.update(Message::Save));
        drop(page.update(Message::Saved(Err("写入失败".into()))));
        assert!(!page.draft_mappings.contains_key("offline"));
        assert!(page.saved_mappings.contains_key("offline"));
        let mut applied = preferences(page.saved.clone(), page.saved_language, true);
        for (id, name) in &page.draft_mappings {
            applied
                .controller_state
                .mapped
                .insert(id.clone(), Vec::new());
            applied
                .controller_state
                .device_names
                .insert(id.clone(), name.clone());
        }
        drop(page.update(Message::Saved(Ok((applied.clone(), Default::default())))));
        let expected = page.saved_mappings.clone();
        drop(page.update(Message::MappingsLoaded(latest.clone(), Ok(latest))));
        assert_eq!(page.saved_mappings, expected);
        assert_eq!(page.draft_mappings, expected);
        drop(page.update(Message::RemoveMapping("other".into())));
        drop(page.update(Message::Reloaded(Ok((applied, Default::default())))));
        assert_eq!(page.draft_mappings, expected);
    }

    #[test]
    fn late_indexes_do_not_restore_removed_sources_or_overwrite_drafts() {
        let mut old = Sources::default();
        old.add("https://removed.example/online_repo.yaml").unwrap();
        let mut page = Page::new(
            PathBuf::from("unused/settings.yaml"),
            old.clone(),
            true,
            None,
        );
        drop(page.enter());
        drop(page.update(Message::Saved(Ok((
            preferences(Sources::default(), page.saved_language, true),
            Default::default(),
        )))));
        drop(page.update(Message::Address(
            "https://draft.example/online_repo.yaml".into(),
        )));
        drop(page.update(Message::Add));
        let draft = page.draft.clone();
        let expired = Catalog {
            indexes: old
                .list()
                .into_iter()
                .map(|source| Index {
                    source,
                    plugins: Vec::new(),
                    fetched_at: Some(1),
                    error: Some("旧请求".into()),
                })
                .collect(),
        };
        for index in expired.indexes.iter().cloned() {
            drop(page.update(Message::CatalogUpdated(old.clone(), Update::Index(index))));
        }
        assert!(page.catalog.indexes.is_empty());
        drop(page.update(Message::Refreshed(old, Ok(expired))));
        assert!(page.catalog.indexes.is_empty());
        assert!(page.refreshing);
        let current = Catalog {
            indexes: Sources::default()
                .list()
                .into_iter()
                .map(|source| Index {
                    source,
                    plugins: Vec::new(),
                    fetched_at: Some(2),
                    error: None,
                })
                .collect(),
        };
        for index in current.indexes.iter().cloned() {
            drop(page.update(Message::CatalogUpdated(
                Sources::default(),
                Update::Index(index),
            )));
        }
        assert_eq!(page.catalog.indexes.len(), 1);
        assert!(page.refreshing);
        drop(page.update(Message::Refreshed(Sources::default(), Ok(current))));
        assert_eq!(page.catalog.indexes.len(), 1);
        assert!(page.catalog.indexes[0].source.is_official());
        assert_eq!(page.catalog.indexes[0].fetched_at, Some(2));
        assert_eq!(page.draft, draft);
        assert_ne!(page.draft, page.saved);
        assert!(!page.refreshing);
        let saved_language = page.saved_language;
        let language = if saved_language == Language::Fr {
            Language::De
        } else {
            Language::Fr
        };
        drop(page.update(Message::Language(language)));
        let selected_theme = padnorm_plugin_api::ControlId {
            plugin: "019b6bae-8fc4-49c9-aef2-2e392d022e7e".into(),
            id: "violet".into(),
        };
        drop(page.update(Message::Theme(Some(selected_theme))));
        assert_eq!(page.draft_theme, None);
        assert_eq!(page.saved_theme, None);
        assert_eq!(page.draft_language, language);
        assert_eq!(page.saved_language, saved_language);
        assert_eq!(crate::i18n::language(), saved_language);
        drop(page.update(Message::Save));
        drop(page.update(Message::Saved(Err("写入失败".into()))));
        assert_eq!(page.error.as_deref(), Some("写入失败"));
        assert_eq!(page.draft, draft);
        assert_eq!(page.saved, Sources::default());
        drop(page.update(Message::Reload));
        drop(page.update(Message::Reloaded(Err("读取失败".into()))));
        assert_eq!(page.error.as_deref(), Some("读取失败"));
        assert_eq!(page.draft, draft);
        assert_eq!(page.saved, Sources::default());
        assert_eq!(page.draft_language, language);
        assert_eq!(page.saved_language, saved_language);
        assert_eq!(crate::i18n::language(), saved_language);
        assert!(page.work.is_none());
        assert_eq!(page.draft_theme, None);
        assert_eq!(page.saved_theme, None);
        drop(page.update(Message::ThemeLoaded(
            page.theme_request - 1,
            Err("旧主题结果".into()),
        )));
        assert_eq!(page.error.as_deref(), Some("读取失败"));
        for message in [
            Message::Saved(Ok((
                preferences(page.saved.clone(), saved_language, true),
                Default::default(),
            ))),
            Message::Reloaded(Ok((
                preferences(page.saved.clone(), saved_language, true),
                Default::default(),
            ))),
        ] {
            assert_eq!(page.update(message).units(), 0);
            assert!(!page.refreshing);
            assert_eq!(page.catalog.indexes.len(), 1);
            assert_eq!(page.catalog.indexes[0].fetched_at, Some(2));
        }
        let mut sources = page.saved.clone();
        sources.add("https://new.example/online_repo.yaml").unwrap();
        assert!(
            page.update(Message::Saved(Ok((
                preferences(sources, saved_language, true),
                Default::default()
            ))))
            .units()
                > 0
        );
        assert!(page.refreshing);
    }
}
