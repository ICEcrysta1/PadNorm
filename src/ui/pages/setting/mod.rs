//! 在线仓库、持久映射与界面语言设置；编辑草稿，保存后应用，文件和网络操作交给后台任务。

use crate::assets::action;
use crate::assets::navigation;
use crate::assets::status;
use crate::i18n::message;
use crate::messages::Category;
use crate::plugins::repository::Catalog;
use crate::plugins::repository::Source;
use crate::plugins::repository::Sources;
use crate::plugins::repository::Update;
use crate::settings::Language;
use crate::settings::PreferenceChanges;
use crate::settings::Settings;
use crate::ui::controls;
use crate::ui::next_retry_delay;
use crate::ui::save_task;
use crate::ui::theme;
use controls::operation_icon;
use iced::Border;
use iced::Color;
use iced::Element;
use iced::Fill;
use iced::Font;
use iced::Padding;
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
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Duration;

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
    pending_external: bool,
    syncing_external: bool,
    refreshing: bool,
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
    ExternalChanged,
    ExternalSynced(Duration, Result<Box<Settings>, String>),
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
            pending_external: false,
            syncing_external: false,
            refreshing: false,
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
        save_task(
            Category::Settings,
            move || {
                let settings = Settings::reconcile_theme_at(&path)?;
                let palette = theme::load(settings.theme.as_ref(), settings.language)?;
                Ok((settings.theme, Box::new(palette)))
            },
            move |result| Message::ThemeLoaded(request, result),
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

    pub(in crate::ui) fn status(&self, status: &crate::mapping::gamepad::Status) -> Task<Message> {
        if self.work.is_none() && self.saved_mappings != status.remembered_devices {
            self.load_mappings()
        } else {
            Task::none()
        }
    }

    fn load_mappings(&self) -> Task<Message> {
        let path = self.path.clone();
        let baseline = self.saved_mappings.clone();
        crate::ui::refresh_task(
            Duration::ZERO,
            None,
            move || {
                Settings::current_at(&path)
                    .map(|settings| settings.controller_state.remembered_devices())
            },
            move |result| {
                Message::MappingsLoaded(baseline, result.map_err(|error| error.to_string()))
            },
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
                #[expect(
                    clippy::disallowed_methods,
                    reason = "在线仓库刷新通过同一消息流发布增量和最终结果"
                )]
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

    fn sync_external(&mut self, delay: Duration) -> Task<Message> {
        if self.work.is_some() || self.syncing_external || !self.pending_external {
            return Task::none();
        }
        self.pending_external = false;
        self.syncing_external = true;
        let path = self.path.clone();
        crate::ui::refresh_task(
            delay,
            Some(Category::Settings),
            move || Settings::reload_at(&path).map(Box::new),
            move |result| Message::ExternalSynced(delay, result.map_err(|error| error.to_string())),
        )
    }

    fn begin_work(&mut self, work: Work) -> PathBuf {
        self.theme_request += 1;
        self.pending_external |= self.syncing_external;
        self.work = Some(work);
        self.path.clone()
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
                        Err(_) => {
                            theme::apply(theme::Palette::default());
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
                    Err(error) => {
                        crate::messages::error(crate::messages::Category::Settings, error);
                    }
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
                    Err(error) => {
                        crate::messages::error(crate::messages::Category::Settings, error);
                    }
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
                let sync = self.sync_external(Duration::ZERO);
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
                        let load_theme = if available {
                            Task::none()
                        } else {
                            self.load_theme()
                        };
                        if sources_changed {
                            self.catalog.indexes.retain(|index| {
                                self.saved.list().contains(&index.source) && index.source.enabled
                            });
                            return Task::batch([self.refresh(), load_theme, sync]);
                        }
                        return Task::batch([load_theme, sync]);
                    }
                    Err(_) => {}
                }
                return sync;
            }
            Message::ExternalChanged => {
                // 通知可能晚于保存完成才送达，重读当前磁盘，不重放通知携带的旧快照。
                self.pending_external = true;
                return self.sync_external(Duration::ZERO);
            }
            Message::ExternalSynced(delay, result) => {
                self.syncing_external = false;
                if self.work.is_some() || self.pending_external {
                    self.pending_external = true;
                    return self.sync_external(Duration::ZERO);
                }
                let settings = match result {
                    Ok(settings) => settings,
                    Err(_) => {
                        self.pending_external = true;
                        return self.sync_external(next_retry_delay(delay));
                    }
                };
                let settings = *settings;
                let theme_changed =
                    settings.language != self.saved_language || settings.theme != self.saved_theme;
                // 更新已保存基线；未脏草稿跟随新值，脏草稿保留，不覆盖用户未保存修改。
                if self.draft_language == self.saved_language {
                    self.draft_language = settings.language;
                }
                self.saved_language = settings.language;
                if self.draft_theme == self.saved_theme {
                    self.draft_theme = settings.theme.clone();
                }
                self.saved_theme = settings.theme;
                if self.draft_restore_mapping == self.saved_restore_mapping {
                    self.draft_restore_mapping = settings.restore_mapping;
                }
                self.saved_restore_mapping = settings.restore_mapping;
                let sources_changed = settings.repositories != self.saved;
                // 仓库按 url 三方合并：草稿改过的仓库优先，外部其它仓库改动保留，
                // 避免整份保留脏草稿导致保存时撤销外部对其它仓库的修改。
                self.draft =
                    Sources::merge_three_way(&self.saved, &self.draft, &settings.repositories);
                self.saved = settings.repositories;
                // 全局应用语言；主题经 load_theme 异步加载应用（与 Saved/Reloaded 一致）。
                crate::i18n::set_language(self.saved_language);
                let load_theme = if theme_changed {
                    self.load_theme()
                } else {
                    Task::none()
                };
                if sources_changed {
                    self.catalog.indexes.retain(|index| {
                        self.saved.list().contains(&index.source) && index.source.enabled
                    });
                    return Task::batch([self.refresh(), load_theme]);
                }
                return load_theme;
            }
            _ if self.work.is_some() => return Task::none(),
            Message::Address(value) => {
                self.address = value;
            }
            Message::Add => match self.draft.add(&self.address) {
                Ok(()) => {
                    self.address.clear();
                }
                Err(error) => {
                    crate::messages::error(crate::messages::Category::Settings, error.to_string());
                }
            },
            Message::Remove(url) => {
                if let Err(error) = self.draft.remove(&url) {
                    crate::messages::error(crate::messages::Category::Settings, error.to_string());
                }
            }
            Message::Toggle(url, enabled) => {
                if let Err(error) = self.draft.set_enabled(&url, enabled) {
                    crate::messages::error(crate::messages::Category::Settings, error.to_string());
                }
            }
            Message::Defaults => {
                self.draft = Sources::default();
                self.draft_language = Language::default();
                self.draft_theme = None;
                self.draft_restore_mapping = true;
                self.draft_mappings = self.saved_mappings.clone();
                self.address.clear();
            }
            Message::Language(language) => {
                self.draft_language = language;
            }
            Message::Theme(selection) => {
                self.draft_theme = selection.filter(|selection| theme::available(Some(selection)));
            }
            Message::RestoreMapping(enabled) => {
                self.draft_restore_mapping = enabled;
            }
            Message::RemoveMapping(id) => {
                self.draft_mappings.remove(&id);
            }
            Message::Save => {
                let path = self.begin_work(Work::Save);
                let sources = self.draft.clone();
                let base_sources = self.saved.clone();
                let changes = PreferenceChanges {
                    language: (self.draft_language != self.saved_language)
                        .then_some(self.draft_language),
                    theme: (self.draft_theme != self.saved_theme).then(|| self.draft_theme.clone()),
                    restore_mapping: (self.draft_restore_mapping != self.saved_restore_mapping)
                        .then_some(self.draft_restore_mapping),
                };
                let removed_mappings: BTreeSet<_> = self
                    .saved_mappings
                    .keys()
                    .filter(|id| !self.draft_mappings.contains_key(*id))
                    .cloned()
                    .collect();
                return save_task(
                    Category::Settings,
                    move || {
                        let mut palette = theme::Palette::default();
                        Settings::save_preferences_at(
                            &path,
                            &base_sources,
                            &sources,
                            changes,
                            &removed_mappings,
                            |settings| {
                                palette = theme::load(settings.theme.as_ref(), settings.language)?;
                                Ok(())
                            },
                        )
                        .map(|settings| (settings, Box::new(palette)))
                    },
                    Message::Saved,
                );
            }
            Message::Reload => {
                let path = self.begin_work(Work::Reload);
                return save_task(
                    Category::Settings,
                    move || {
                        Settings::reload_at(&path)?;
                        let settings = Settings::reconcile_theme_at(&path)?;
                        let palette = theme::load(settings.theme.as_ref(), settings.language)?;
                        Ok((settings, Box::new(palette)))
                    },
                    Message::Reloaded,
                );
            }
        }
        Task::none()
    }

    pub(in crate::ui) fn view(&self) -> Element<'_, Message> {
        let editable = self.work.is_none();
        let title = row![
            controls::label(message::settings_title())
                .font(Font {
                    weight: font::Weight::Semibold,
                    ..theme::FONT
                })
                .size(24)
                .line_height(Pixels(35.0))
                .color(theme::text_bright())
                .width(Fill),
            controls::button(
                row![
                    operation_icon(action::ROTATE_CCW, 14, theme::text_primary()),
                    controls::label(message::ui_reload())
                ]
                .spacing(7)
                .align_y(iced::Center),
                controls::ButtonTone::Standard,
            )
            .height(38)
            .on_press_maybe(editable.then_some(Message::Reload)),
            controls::button(
                row![
                    operation_icon(action::CHECK, 14, theme::success_foreground()),
                    controls::label(message::ui_save_apply()).color_maybe(None::<Color>)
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
        let header = column![controls::caption(message::settings_breadcrumb()), title].spacing(5);
        let (status, color) = match self.work {
            Some(Work::Save) => (message::ui_saving(), theme::warning()),
            Some(Work::Reload) => (message::settings_status_reloading(), theme::warning()),
            None if self.draft != self.saved
                || self.draft_language != self.saved_language
                || self.draft_theme != self.saved_theme
                || self.draft_restore_mapping != self.saved_restore_mapping
                || self.draft_mappings != self.saved_mappings =>
            {
                (message::settings_status_dirty(), theme::warning())
            }
            None if self.refreshing => (message::settings_status_loading_sources(), theme::curve()),
            None => (message::settings_status_synced(), theme::success_outline()),
        };
        let status = container(
            row![
                row![
                    operation_icon(navigation::LAYERS, 14, theme::curve()),
                    controls::label(message::settings_global_configuration())
                        .color(theme::text_bright())
                ]
                .spacing(9)
                .align_y(iced::Center)
                .width(Fill),
                controls::caption(crate::i18n::display::status_with_bullet(status)).color(color),
                controls::button(
                    controls::caption(message::ui_defaults()),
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
            container(controls::caption(message::settings_online_repositories())).padding(
                Padding {
                    bottom: 10.0,
                    ..Padding::ZERO
                },
            ),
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
                controls::label(message::settings_add_repository()).line_height(Pixels(19.0)),
                controls::caption(message::settings_repository_address_hint())
                    .line_height(Pixels(16.0)),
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
                                    action::PLUS,
                                    13,
                                    theme::success_foreground()
                                ))
                                .width(14)
                                .height(14),
                                controls::caption(message::ui_add()).color_maybe(None::<Color>)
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
        list = list
            .push(container(add).padding(12))
            .push(controls::divider())
            .push(
                container(
                    row![
                        operation_icon(status::SHIELD_ALERT, 13, theme::warning()),
                        controls::caption(message::settings_repository_warning()).width(Fill),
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
        // 按配置中的语言代码排列。
        let languages = [
            Language::De,
            Language::En,
            Language::Fr,
            Language::Ja,
            Language::Ko,
            Language::ZhHans,
            Language::ZhHant,
        ];
        let mut mapping = column![
            container(controls::caption(message::settings_persistent_mapping())).padding(Padding {
                bottom: 10.0,
                ..Padding::ZERO
            }),
            container(
                row![
                    column![
                        controls::label(message::settings_restore_mapping())
                            .line_height(Pixels(19.0)),
                        controls::caption(message::settings_restore_mapping_hint())
                            .line_height(Pixels(16.0)),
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
                            controls::label(if name.is_empty() {
                                message::settings_remembered_controller()
                            } else {
                                name.as_str()
                            })
                            .line_height(Pixels(19.0))
                            .width(Fill),
                            controls::button(
                                container(operation_icon(action::TRASH, 13, theme::text()))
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
            mapping = mapping.push(
                container(controls::caption(message::settings_no_remembered_devices())).padding(12),
            );
        }
        let mut themes = vec![ThemeChoice {
            selection: None,
            name: message::settings_default_theme().to_owned(),
        }];
        if let Ok(registry) = crate::plugins::registry() {
            themes.extend(registry.themes().map(|(manifest, item)| {
                ThemeChoice {
                    selection: Some(padnorm_plugin_api::ControlId {
                        plugin: manifest.guid.clone(),
                        id: item.id.clone(),
                    }),
                    name: crate::i18n::localized_text(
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
            container(controls::caption(message::settings_other())).padding(Padding {
                bottom: 10.0,
                ..Padding::ZERO
            }),
            container(
                row![
                    column![
                        controls::label(message::settings_interface_language())
                            .line_height(Pixels(19.0)),
                        controls::caption(message::settings_interface_language_hint())
                            .line_height(Pixels(16.0)),
                    ]
                    .spacing(3)
                    .width(Fill),
                    container(controls::select(
                        &languages,
                        Some(self.draft_language),
                        editable.then_some(Message::Language),
                        ToString::to_string,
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
                        controls::label(message::settings_color_theme()).line_height(Pixels(19.0)),
                        controls::caption(message::settings_color_theme_hint())
                            .line_height(Pixels(16.0)),
                    ]
                    .spacing(3)
                    .width(Fill),
                    container(controls::select(
                        &themes,
                        selected_theme,
                        editable.then_some(|theme: ThemeChoice| Message::Theme(theme.selection)),
                        ToString::to_string,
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
        ];
        let list = column![list, mapping, other].spacing(20);
        let content = column![header, status].spacing(20);
        controls::list_panel(content, list)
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
            message::settings_pending_apply().to_owned()
        } else if !source.enabled {
            message::plugin_disabled().to_owned()
        } else if let Some(index) = index {
            if index.error.is_some() {
                if index.fetched_at.is_some() {
                    message::plugin_previous_count(&(index.plugins.len()))
                } else {
                    message::plugin_fetch_failed().to_owned()
                }
            } else if official {
                message::plugin_count(&(index.plugins.len()))
            } else {
                message::plugin_index_updated(
                    &(crate::i18n::display::elapsed(index.fetched_at.unwrap_or_default())),
                )
            }
        } else if self.refreshing {
            message::ui_reading().to_owned()
        } else {
            message::ui_unread().to_owned()
        };
        let name = if official {
            message::plugin_official_repository().to_owned()
        } else {
            source
                .url
                .parse::<ureq::http::Uri>()
                .ok()
                .and_then(|uri| uri.host().map(str::to_owned))
                .unwrap_or_else(|| message::plugin_third_party_repository().into())
        };
        let description = column![
            controls::label(name).line_height(Pixels(19.0)),
            controls::caption(crate::i18n::display::detail(&source.url, detail))
                .line_height(Pixels(16.0)),
        ]
        .spacing(3)
        .width(Fill);
        let actions: Element<'_, Message> = if official {
            container(
                row![
                    operation_icon(status::SHIELD_CHECK, 12, theme::blue_text()),
                    controls::caption(message::ui_official()).color(theme::blue_text()),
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
                    container(operation_icon(action::TRASH, 13, theme::text())).center(30),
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

#[cfg(test)]
#[path = "../../../../tests/src/ui/pages/setting/mod_test.rs"]
mod tests;
