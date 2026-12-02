//! 设置草稿、磁盘基线及后台操作。

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use iced_controls::runtime::Task;

use super::Message;
use crate::files::background::Background;
use crate::integrations::output::Category;
use crate::integrations::output::Output;
use crate::plugins::Registry;
use crate::plugins::repository::Sources;
use crate::settings::Language;
use crate::settings::PreferenceChanges;
use crate::settings::Settings;
use crate::ui::task::Operation;
use crate::ui::task::background_task;
use crate::ui::task::next_retry_delay;
use crate::ui::theme;

#[derive(Clone, Copy)]
pub(in crate::ui::pages::setting) enum Work {
    Save,
    Reload,
}

#[derive(Clone)]
pub(in crate::ui) struct Page {
    output: Output,
    path: PathBuf,
    saved: Sources,
    pub(in crate::ui::pages::setting) draft: Sources,
    saved_language: Language,
    pub(in crate::ui::pages::setting) draft_language: Language,
    saved_theme: Option<padnorm_plugin_api::ControlId>,
    pub(in crate::ui::pages::setting) draft_theme: Option<padnorm_plugin_api::ControlId>,
    registry: Option<Arc<Registry>>,
    theme_request: u64,
    pub(in crate::ui) theme_loading: bool,
    pub(in crate::ui) palette: theme::Palette,
    saved_restore_mapping: bool,
    pub(in crate::ui::pages::setting) draft_restore_mapping: bool,
    saved_mappings: BTreeMap<String, String>,
    pub(in crate::ui::pages::setting) draft_mappings: BTreeMap<String, String>,
    pub(in crate::ui::pages::setting) address: String,
    preferences: Operation<Work>,
    external_sync: Operation,
    pending_external: bool,
}

impl Page {
    pub(in crate::ui) fn sources(&self) -> &Sources {
        &self.saved
    }

    pub(in crate::ui::pages::setting) fn preference_work(&self) -> Option<&Work> {
        self.preferences.active()
    }

    pub(in crate::ui::pages::setting) fn draft_changed(&self) -> bool {
        self.draft != self.saved
            || self.draft_language != self.saved_language
            || self.draft_theme != self.saved_theme
            || self.draft_restore_mapping != self.saved_restore_mapping
            || self.draft_mappings != self.saved_mappings
    }

    pub(in crate::ui) fn new(
        path: PathBuf,
        sources: Sources,
        restore_mapping: bool,
        selected_theme: Option<padnorm_plugin_api::ControlId>,
        output: Output,
    ) -> Self {
        let language = crate::settings::language();
        Self {
            output,
            path,
            saved: sources.clone(),
            draft: sources,
            saved_language: language,
            draft_language: language,
            saved_theme: selected_theme.clone(),
            draft_theme: selected_theme,
            registry: None,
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

    pub(in crate::ui) fn set_registry(&mut self, registry: Arc<Registry>) {
        self.registry = Some(registry);
    }

    fn theme_available(&self, selection: Option<&padnorm_plugin_api::ControlId>) -> bool {
        selection.is_none_or(|selection| {
            self.registry
                .as_ref()
                .is_some_and(|registry| registry.theme_plugin(selection).is_some())
        })
    }

    pub(in crate::ui) fn load_theme(&mut self) -> Task<Message> {
        self.theme_request += 1;
        self.theme_loading = true;
        let request = self.theme_request;
        // 启动扫描完成前保留设置里的主题，由后台求值在已发布的快照上校验。
        if let Some(registry) = &self.registry {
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
            Background::Save(Category::Settings, self.output.clone()),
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
                            if self.registry.is_some() && !self.theme_available(selection.as_ref())
                            {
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
                        self.output.error(Category::Settings, error);
                    }
                }
                return Task::none();
            }
            Message::Saved(result) | Message::Reloaded(result) => {
                self.preferences.finish();
                let sync = self.sync_external(Duration::ZERO);
                let Ok(saved) = result else {
                    return sync;
                };
                let (settings, palette) = *saved;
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
                crate::ui::display::set_language(language);
                let available = self.theme_available(self.saved_theme.as_ref());
                if available {
                    self.palette.apply(palette);
                }
                self.address.clear();
                let load_theme = if available {
                    Task::none()
                } else {
                    self.load_theme()
                };
                return Task::batch([load_theme, sync]);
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
                crate::ui::display::set_language(self.saved_language);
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
                    self.output.error(
                        Category::Settings,
                        crate::integrations::errors::to_text(&error),
                    );
                }
            },
            Message::Remove(url) => {
                if let Err(error) = self.draft.remove(&url) {
                    self.output.error(
                        Category::Settings,
                        crate::integrations::errors::to_text(&error),
                    );
                }
            }
            Message::Toggle(url, enabled) => {
                if let Err(error) = self.draft.set_enabled(&url, enabled) {
                    self.output.error(
                        Category::Settings,
                        crate::integrations::errors::to_text(&error),
                    );
                }
            }
            Message::Defaults => {
                self.draft = Sources::default();
                self.draft_language = crate::settings::system_language();
                self.draft_theme = None;
                self.draft_restore_mapping = true;
                self.draft_mappings = self.saved_mappings.clone();
                self.address.clear();
            }
            Message::Language(language) => {
                self.draft_language = language;
            }
            Message::Theme(selection) => {
                self.draft_theme =
                    selection.filter(|selection| self.theme_available(Some(selection)));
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
                        Background::Save(Category::Settings, self.output.clone()),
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
                            .map(|settings| Box::new((settings, palette)))
                        },
                        Message::Saved,
                    )
                });
            }
            Message::Reload => {
                let path = self.prepare_preferences();
                return self.preferences.run(Work::Reload, || {
                    background_task(
                        Background::Save(Category::Settings, self.output.clone()),
                        move |_| {
                            Settings::reload_at(&path)?;
                            let settings = Settings::reconcile_theme_at(&path)?;
                            let palette = theme::load(settings.theme.as_ref(), settings.language)?;
                            Ok(Box::new((settings, palette)))
                        },
                        Message::Reloaded,
                    )
                });
            }
        }
        Task::none()
    }
}

#[cfg(test)]
#[path = "../../../../../tests/src/ui/pages/setting/state/page_test.rs"]
mod tests;
