//! 在线仓库、持久映射与界面语言设置；编辑草稿，保存后应用，文件和网络操作交给后台任务。

use crate::assets::action;
use crate::assets::navigation;
use crate::assets::status;
use crate::i18n::message;
use crate::messages::Category;
use crate::plugins::repository::Catalog;
use crate::plugins::repository::Source;
use crate::plugins::repository::Sources;
use crate::settings::Language;
use crate::settings::PreferenceChanges;
use crate::settings::Settings;
use crate::settings::file::Background;
use crate::ui::Operation;
use crate::ui::background_task;
use crate::ui::controls;
use crate::ui::next_retry_delay;
use crate::ui::theme::Palette;
use crate::ui::theme::{self};
use controls::operation_icon;
use iced::Border;
use iced::Color;
use iced::Element;
use iced::Fill;
use iced::Font;
use iced::Padding;
use iced::Pixels;
use iced::Task;
use iced::font;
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
    pub(in crate::ui) theme_loading: bool,
    pub(in crate::ui) palette: theme::Palette,
    saved_restore_mapping: bool,
    draft_restore_mapping: bool,
    saved_mappings: BTreeMap<String, String>,
    draft_mappings: BTreeMap<String, String>,
    address: String,
    preferences: Operation<Work>,
    external_sync: Operation,
    pending_external: bool,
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
}

impl Page {
    pub(in crate::ui) fn sources(&self) -> &Sources {
        &self.saved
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
            theme_loading: false,
            palette: theme::Palette::default(),
            saved_restore_mapping: restore_mapping,
            draft_restore_mapping: restore_mapping,
            saved_mappings: BTreeMap::new(),
            draft_mappings: BTreeMap::new(),
            address: String::new(),
            preferences: Operation::default(),
            external_sync: Operation::default(),
            pending_external: false,
        }
    }

    pub(in crate::ui) fn load_theme(&mut self) -> Task<Message> {
        self.theme_request += 1;
        self.theme_loading = true;
        let request = self.theme_request;
        // 启动扫描完成前保留设置里的主题，由后台求值在已发布的快照上校验。
        if let Some(registry) = crate::plugins::registry_snapshot() {
            let missing = |selection: &padnorm_plugin_api::ControlId| {
                registry.theme_plugin(selection).is_none()
            };
            if self.saved_theme.as_ref().is_some_and(missing) {
                self.saved_theme = None;
                self.palette.apply(theme::Palette::default());
            }
            if self.draft_theme.as_ref().is_some_and(missing) {
                self.draft_theme = None;
            }
        }
        let path = self.path.clone();
        background_task(
            Background::Save(Category::Settings),
            move |_| {
                let settings = Settings::reconcile_theme_at(&path)?;
                let palette = theme::load(settings.theme.as_ref(), settings.language)?;
                Ok((settings.theme, Box::new(palette)))
            },
            move |result| Message::ThemeLoaded(request, result),
        )
    }

    pub(in crate::ui) fn enter(&self) -> Task<Message> {
        self.load_mappings()
    }

    pub(in crate::ui) fn status(
        &self,
        remembered_devices: &BTreeMap<String, String>,
    ) -> Task<Message> {
        if !self.preferences.running() && &self.saved_mappings != remembered_devices {
            self.load_mappings()
        } else {
            Task::none()
        }
    }

    fn load_mappings(&self) -> Task<Message> {
        let path = self.path.clone();
        let baseline = self.saved_mappings.clone();
        background_task(
            Background::Refresh(Duration::ZERO),
            move |_| {
                Settings::current_at(&path)
                    .map(|settings| settings.controller_state.remembered_devices())
            },
            move |result| Message::MappingsLoaded(baseline, result),
        )
    }

    fn sync_external(&mut self, delay: Duration) -> Task<Message> {
        if self.preferences.running() || !self.pending_external {
            return Task::none();
        }
        self.external_sync.run((), || {
            self.pending_external = false;
            let path = self.path.clone();
            background_task(
                Background::Refresh(delay),
                move |_| Settings::current_at(&path).map(Box::new),
                move |result| Message::ExternalSynced(delay, result),
            )
        })
    }

    fn prepare_preferences(&mut self) -> PathBuf {
        self.theme_request += 1;
        self.theme_loading = false;
        self.pending_external |= self.external_sync.running();
        self.path.clone()
    }

    pub(in crate::ui) fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ThemeLoaded(request, result) => {
                if request == self.theme_request && !self.preferences.running() {
                    match result {
                        Ok((selection, palette)) => {
                            if !theme::available(selection.as_ref()) {
                                return self.load_theme();
                            }
                            if self.draft_theme == self.saved_theme {
                                self.draft_theme = selection.clone();
                            }
                            self.saved_theme = selection;
                            self.palette.apply(*palette);
                        }
                        Err(_) => {
                            self.palette.apply(theme::Palette::default());
                        }
                    }
                    self.theme_loading = false;
                }
                return Task::none();
            }
            Message::MappingsLoaded(baseline, result) => {
                if self.preferences.running() || baseline != self.saved_mappings {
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
            Message::Saved(result) | Message::Reloaded(result) => {
                self.preferences.finish();
                let sync = self.sync_external(Duration::ZERO);
                match result {
                    Ok((settings, palette)) => {
                        self.theme_request += 1;
                        self.theme_loading = false;
                        let sources = settings.repositories;
                        let language = settings.language;
                        let restore_mapping = settings.restore_mapping;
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
                            self.palette.apply(*palette);
                        }
                        self.address.clear();
                        let load_theme = if available {
                            Task::none()
                        } else {
                            self.load_theme()
                        };
                        return Task::batch([load_theme, sync]);
                    }
                    Err(_) => {}
                }
                return sync;
            }
            Message::ExternalChanged => {
                // 通知可能晚于保存完成才送达，读取当前已应用设置，避免重放通知中的旧快照。
                self.pending_external = true;
                return self.sync_external(Duration::ZERO);
            }
            Message::ExternalSynced(delay, result) => {
                self.external_sync.finish();
                if self.preferences.running() || self.pending_external {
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
                return load_theme;
            }
            _ if self.preferences.running() => return Task::none(),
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
                let path = self.prepare_preferences();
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
                return self.preferences.run(Work::Save, || {
                    background_task(
                        Background::Save(Category::Settings),
                        move |_| {
                            let mut palette = theme::Palette::default();
                            Settings::save_preferences_at(
                                &path,
                                &base_sources,
                                &sources,
                                changes,
                                &removed_mappings,
                                |settings| {
                                    palette =
                                        theme::load(settings.theme.as_ref(), settings.language)?;
                                    Ok(())
                                },
                            )
                            .map(|settings| (settings, Box::new(palette)))
                        },
                        Message::Saved,
                    )
                });
            }
            Message::Reload => {
                let path = self.prepare_preferences();
                return self.preferences.run(Work::Reload, || {
                    background_task(
                        Background::Save(Category::Settings),
                        move |_| {
                            Settings::reload_at(&path)?;
                            let settings = Settings::reconcile_theme_at(&path)?;
                            let palette = theme::load(settings.theme.as_ref(), settings.language)?;
                            Ok((settings, Box::new(palette)))
                        },
                        Message::Reloaded,
                    )
                });
            }
        }
        Task::none()
    }

    pub(in crate::ui) fn view<'a>(
        &'a self,
        palette: Palette,
        catalog: &'a Catalog,
        refreshing: bool,
        registry: &crate::plugins::Registry,
    ) -> Element<'a, Message> {
        let editable = !self.preferences.running();
        let title = row![
            controls::label(palette, message::settings_title())
                .font(Font {
                    weight: font::Weight::Semibold,
                    ..theme::FONT
                })
                .size(24)
                .line_height(Pixels(35.0))
                .color(palette.text_bright)
                .width(Fill),
            controls::button(
                palette,
                row![
                    operation_icon(action::ROTATE_CCW, 14, palette.text_primary),
                    controls::label(palette, message::ui_reload())
                ]
                .spacing(7)
                .align_y(iced::Center),
                controls::ButtonTone::Standard,
            )
            .height(38)
            .on_press_maybe(editable.then_some(Message::Reload)),
            controls::button(
                palette,
                row![
                    operation_icon(action::CHECK, 14, palette.success_foreground),
                    controls::label(palette, message::ui_save_apply()).color_maybe(None::<Color>)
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
        let header = column![
            controls::caption(palette, message::settings_breadcrumb()),
            title
        ]
        .spacing(5);
        let (status, color) = match self.preferences.active() {
            Some(Work::Save) => (message::ui_saving(), palette.warning),
            Some(Work::Reload) => (message::settings_status_reloading(), palette.warning),
            None if self.draft != self.saved
                || self.draft_language != self.saved_language
                || self.draft_theme != self.saved_theme
                || self.draft_restore_mapping != self.saved_restore_mapping
                || self.draft_mappings != self.saved_mappings =>
            {
                (message::settings_status_dirty(), palette.warning)
            }
            None if refreshing => (message::settings_status_loading_sources(), palette.curve),
            None => (message::settings_status_synced(), palette.success_outline),
        };
        let status = container(
            row![
                row![
                    operation_icon(navigation::LAYERS, 14, palette.curve),
                    controls::label(palette, message::settings_global_configuration())
                        .color(palette.text_bright)
                ]
                .spacing(9)
                .align_y(iced::Center)
                .width(Fill),
                controls::caption(palette, crate::i18n::display::status_with_bullet(status))
                    .color(color),
                controls::button(
                    palette,
                    controls::caption(palette, message::ui_defaults()),
                    controls::ButtonTone::Text
                )
                .on_press_maybe(editable.then_some(Message::Defaults)),
            ]
            .spacing(10)
            .align_y(iced::Center),
        )
        .padding(12)
        .style(move |_| container::Style {
            background: Some(palette.control.into()),
            border: Border {
                radius: 6.0.into(),
                ..Border::default()
            },
            ..container::Style::default()
        });
        let mut list = Column::new().width(Fill).push(
            container(controls::caption(
                palette,
                message::settings_online_repositories(),
            ))
            .padding(Padding {
                bottom: 10.0,
                ..Padding::ZERO
            }),
        );
        for source in self.draft.list() {
            list = list
                .push(self.source_row(palette, catalog, refreshing, source))
                .push(controls::divider(palette));
        }
        let input = controls::input(
            palette,
            "https://example.com/online_repo.yaml",
            &self.address,
        )
        .width(340)
        .size(12)
        .line_height(Pixels(17.0))
        .padding([6.5, 12.0])
        .on_input_maybe(editable.then_some(Message::Address))
        .on_submit_maybe(editable.then_some(Message::Add))
        .style(move |theme, status| {
            let mut style = controls::input_style(palette, theme, status);
            style.background = palette.panel.into();
            style.placeholder = palette.text_tertiary;
            style
        });
        let add = row![
            column![
                controls::label(palette, message::settings_add_repository())
                    .line_height(Pixels(19.0)),
                controls::caption(palette, message::settings_repository_address_hint())
                    .line_height(Pixels(16.0)),
            ]
            .spacing(3)
            .width(Fill),
            row![
                input,
                controls::button(
                    palette,
                    column![
                        container(
                            row![
                                // 偶数图标槽让13px SVG落在整像素上，避免30px按钮中半像素采样丢线。
                                container(operation_icon(
                                    action::PLUS,
                                    13,
                                    palette.success_foreground
                                ))
                                .width(14)
                                .height(14),
                                controls::caption(palette, message::ui_add())
                                    .color_maybe(None::<Color>)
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
            .push(controls::divider(palette))
            .push(
                container(
                    row![
                        operation_icon(status::SHIELD_ALERT, 13, palette.warning),
                        controls::caption(palette, message::settings_repository_warning())
                            .width(Fill),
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
        let mut mapping = column![
            container(controls::caption(
                palette,
                message::settings_persistent_mapping()
            ))
            .padding(Padding {
                bottom: 10.0,
                ..Padding::ZERO
            }),
            container(
                row![
                    column![
                        controls::label(palette, message::settings_restore_mapping())
                            .line_height(Pixels(19.0)),
                        controls::caption(palette, message::settings_restore_mapping_hint())
                            .line_height(Pixels(16.0)),
                    ]
                    .spacing(3)
                    .width(Fill),
                    controls::toggle(
                        palette,
                        self.draft_restore_mapping,
                        editable.then_some(Message::RestoreMapping(!self.draft_restore_mapping))
                    ),
                ]
                .spacing(12)
                .align_y(iced::Center),
            )
            .padding(12),
            controls::divider(palette),
        ];
        for (id, name) in &self.draft_mappings {
            mapping = mapping
                .push(
                    container(
                        row![
                            controls::label(
                                palette,
                                if name.is_empty() {
                                    message::settings_remembered_controller()
                                } else {
                                    name.as_str()
                                }
                            )
                            .line_height(Pixels(19.0))
                            .width(Fill),
                            controls::button(
                                palette,
                                container(operation_icon(action::TRASH, 13, palette.text))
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
                .push(controls::divider(palette));
        }
        if self.draft_mappings.is_empty() {
            mapping = mapping.push(
                container(controls::caption(
                    palette,
                    message::settings_no_remembered_devices(),
                ))
                .padding(12),
            );
        }
        let mut themes = vec![ThemeChoice {
            selection: None,
            name: message::settings_default_theme().to_owned(),
        }];
        themes.extend(registry.themes().map(|(manifest, item)| {
            ThemeChoice {
                selection: Some(padnorm_plugin_api::ControlId {
                    plugin: manifest.guid.clone(),
                    id: item.id.clone(),
                }),
                name: crate::i18n::localized_text(&item.name, manifest.default_language.as_deref())
                    .to_owned(),
            }
        }));
        // 默认配色固定在首位，其余配色按当前显示名称排序，忽略大小写。
        themes[1..].sort_by_cached_key(|theme| theme.name.to_lowercase());
        let selected_theme = themes
            .iter()
            .find(|theme| theme.selection == self.draft_theme)
            .cloned();
        let other = column![
            container(controls::caption(palette, message::settings_other())).padding(Padding {
                bottom: 10.0,
                ..Padding::ZERO
            }),
            container(
                row![
                    column![
                        controls::label(palette, message::settings_interface_language())
                            .line_height(Pixels(19.0)),
                        controls::caption(palette, message::settings_interface_language_hint())
                            .line_height(Pixels(16.0)),
                    ]
                    .spacing(3)
                    .width(Fill),
                    container(controls::select(
                        palette,
                        Language::ALL,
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
            controls::divider(palette),
            container(
                row![
                    column![
                        controls::label(palette, message::settings_color_theme())
                            .line_height(Pixels(19.0)),
                        controls::caption(palette, message::settings_color_theme_hint())
                            .line_height(Pixels(16.0)),
                    ]
                    .spacing(3)
                    .width(Fill),
                    container(controls::select(
                        palette,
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
            controls::divider(palette),
        ];
        let list = column![list, mapping, other].spacing(20);
        let content = column![header, status].spacing(20);
        controls::list_panel(palette, content, list)
    }

    fn source_row(
        &self,
        palette: Palette,
        catalog: &Catalog,
        refreshing: bool,
        source: Source,
    ) -> Element<'_, Message> {
        let editable = !self.preferences.running();
        let official = source.is_official();
        let index = catalog.indexes.iter().find(|index| index.source == source);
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
        } else if refreshing {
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
            controls::label(palette, name).line_height(Pixels(19.0)),
            controls::caption(palette, crate::i18n::display::detail(&source.url, detail))
                .line_height(Pixels(16.0)),
        ]
        .spacing(3)
        .width(Fill);
        let actions: Element<'_, Message> = if official {
            container(
                row![
                    operation_icon(status::SHIELD_CHECK, 12, palette.blue_text),
                    controls::caption(palette, message::ui_official()).color(palette.blue_text),
                ]
                .spacing(6)
                .align_y(iced::Center),
            )
            .width(100)
            .height(30)
            .padding([5, 9])
            .align_x(iced::Center)
            .align_y(iced::Center)
            .style(move |_| container::Style {
                background: Some(palette.accent_background.into()),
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
                    palette,
                    source.enabled,
                    editable.then(|| Message::Toggle(source.url.clone(), !source.enabled))
                ),
                Space::new().width(Fill),
                controls::button(
                    palette,
                    container(operation_icon(action::TRASH, 13, palette.text)).center(30),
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
