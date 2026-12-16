//! 设置草稿、磁盘基线及后台操作。

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use iced_controls::runtime::Task;
use padnorm_core::files::background::Background;
use padnorm_core::integrations::errors::to_text;
use padnorm_core::integrations::output::Category;
use padnorm_core::integrations::output::Output;
use padnorm_core::plugins::PluginItemRef;
use padnorm_core::plugins::Registry;
use padnorm_core::plugins::ThemeSession;
use padnorm_core::plugins::repository::Sources;
use padnorm_core::settings::Language;
use padnorm_core::settings::PreferenceChanges;
use padnorm_core::settings::Settings;
use padnorm_platform::discovery::same_path;
use padnorm_platform::gamepad::find_by_path;

use super::Message;
use super::message::Appearance;
use super::message::AppliedPreferences;
use crate::ui::configuration::GuiSettings;
use crate::ui::task::Operation;
use crate::ui::task::background_task;
use crate::ui::task::next_retry_delay;
use crate::ui::theme;

#[derive(Clone, Copy)]
pub(in crate::ui::pages::setting) enum Work {
    Save,
    Reload,
}

#[derive(Clone, Copy)]
enum ThemeLoad {
    Idle,
    Settings,
    Refresh,
}

struct DraftPreferences {
    base: Sources,
    sources: Sources,
    changes: PreferenceChanges,
    removed_mappings: BTreeSet<String>,
    theme: Option<Option<PluginItemRef>>,
    session: Option<Arc<ThemeSession>>,
    font: Option<Option<String>>,
}

#[derive(Clone)]
pub(in crate::ui) struct Page {
    output: Output,
    path: PathBuf,
    gui_path: PathBuf,
    saved: Sources,
    pub(in crate::ui::pages::setting) draft: Sources,
    saved_language: Language,
    pub(in crate::ui::pages::setting) draft_language: Language,
    saved_theme: Option<PluginItemRef>,
    pub(in crate::ui::pages::setting) draft_theme: Option<PluginItemRef>,
    saved_font: Option<String>,
    pub(in crate::ui::pages::setting) draft_font: Option<String>,
    registry: Option<Arc<Registry>>,
    theme_request: u64,
    theme_load: ThemeLoad,
    pending_refresh: Option<u64>,
    pub(in crate::ui) theme: theme::Runtime,
    saved_restore_mapping: bool,
    pub(in crate::ui::pages::setting) draft_restore_mapping: bool,
    saved_mappings: BTreeMap<String, String>,
    pub(in crate::ui::pages::setting) draft_mappings: BTreeMap<String, String>,
    pub(in crate::ui::pages::setting) address: String,
    preferences: Operation<Work>,
    external_sync: Operation,
    pending_external: bool,
    pending_appearance: bool,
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
            || self.draft_font != self.saved_font
            || self.draft_restore_mapping != self.saved_restore_mapping
            || self.draft_mappings != self.saved_mappings
    }

    pub(in crate::ui) fn new(
        directory: PathBuf,
        sources: Sources,
        language: Language,
        restore_mapping: bool,
        gui: &GuiSettings,
        output: Output,
    ) -> Self {
        let mut theme = theme::Runtime::default();
        theme.set_font(gui.font.as_deref());
        Self {
            output,
            path: directory.join("settings.yaml"),
            gui_path: GuiSettings::path_in(&directory),
            saved: sources.clone(),
            draft: sources,
            saved_language: language,
            draft_language: language,
            saved_theme: gui.theme.clone(),
            draft_theme: gui.theme.clone(),
            saved_font: gui.font.clone(),
            draft_font: gui.font.clone(),
            registry: None,
            theme_request: 0,
            theme_load: ThemeLoad::Idle,
            pending_refresh: None,
            theme,
            saved_restore_mapping: restore_mapping,
            draft_restore_mapping: restore_mapping,
            saved_mappings: BTreeMap::new(),
            draft_mappings: BTreeMap::new(),
            address: String::new(),
            preferences: Operation::default(),
            external_sync: Operation::default(),
            pending_external: false,
            pending_appearance: false,
        }
    }

    pub(in crate::ui) fn set_registry(&mut self, registry: Arc<Registry>) -> bool {
        self.registry = Some(registry);
        !self.theme_available(self.saved_theme.as_ref())
            || !self.theme_available(self.draft_theme.as_ref())
    }

    fn theme_available(&self, selection: Option<&PluginItemRef>) -> bool {
        selection.is_none_or(|selection| {
            self.registry
                .as_ref()
                .is_some_and(|registry| registry.has_theme(selection))
        })
    }

    pub(in crate::ui) fn gui_settings_changed(&mut self, settings: &GuiSettings) -> Task<Message> {
        if self.preferences.running() {
            self.pending_appearance = true;
            return Task::none();
        }
        self.apply_saved_font(settings.font.clone());
        if settings.theme == self.saved_theme && !self.theme_loading() {
            return Task::none();
        }
        let settings = settings.clone();
        self.load_theme_from(move |_| Ok(settings))
    }

    pub(in crate::ui) fn load_theme(&mut self) -> Task<Message> {
        if self.preferences.running() {
            self.pending_appearance = true;
            return Task::none();
        }
        self.load_theme_from(GuiSettings::read_at)
    }

    pub(in crate::ui) fn theme_loading(&self) -> bool {
        matches!(self.theme_load, ThemeLoad::Settings)
    }

    fn refresh_pending_theme(&mut self) -> Task<Message> {
        // 忙时合并通知。设置生效后若已切换主题，旧主题的通知随之失效。
        if !matches!(self.theme_load, ThemeLoad::Idle)
            || self.preferences.running()
            || self.pending_refresh.take() != Some(self.theme.generation())
        {
            return Task::none();
        }
        let session = self.theme.session.clone();
        let language = self.saved_language;
        self.theme_request += 1;
        self.theme_load = ThemeLoad::Refresh;
        let request = self.theme_request;
        background_task(
            Background::Refresh(Duration::ZERO),
            move |_| theme::refresh(session, language).map(Box::new),
            move |result| Message::ThemeRefreshed(request, result),
        )
    }

    fn apply_saved_font(&mut self, font: Option<String>) {
        if self.draft_font == self.saved_font {
            self.draft_font.clone_from(&font);
        }
        self.theme.set_font(font.as_deref());
        self.saved_font = font;
    }

    fn load_theme_from(
        &mut self,
        read: impl FnOnce(&Path) -> io::Result<GuiSettings> + Send + 'static,
    ) -> Task<Message> {
        self.theme_request += 1;
        self.theme_load = ThemeLoad::Settings;
        let request = self.theme_request;
        // 启动扫描完成前保留设置里的主题，由后台求值在已发布的快照上校验。
        if let Some(registry) = &self.registry {
            let missing = |selection: &PluginItemRef| !registry.has_theme(selection);
            if self.saved_theme.as_ref().is_some_and(missing) {
                self.saved_theme = None;
                self.theme.select(None, theme::Loaded::default());
            }
            if self.draft_theme.as_ref().is_some_and(missing) {
                self.draft_theme = None;
            }
        }
        let gui_path = self.gui_path.clone();
        let language = self.saved_language;
        let session = self.theme.session.clone();
        background_task(
            Background::Save(Category::Settings, self.output.clone()),
            move |_| {
                let gui = read(&gui_path)?;
                Ok(load_appearance(&gui_path, gui, language, session.as_ref()))
            },
            move |result| Message::ThemeLoaded(request, result),
        )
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

    pub(in crate::ui) fn load_mappings(&self) -> Task<Message> {
        let path = self.path.clone();
        let baseline = self.saved_mappings.clone();
        background_task(
            Background::Refresh(Duration::ZERO),
            move |_| Settings::current_at(&path).map(|settings| settings.remembered_devices()),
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
        self.theme_load = ThemeLoad::Idle;
        self.pending_external |= self.external_sync.running();
        self.path.clone()
    }

    fn sync_after_preferences(&mut self) -> Task<Message> {
        let appearance = if std::mem::take(&mut self.pending_appearance) {
            self.load_theme()
        } else {
            self.refresh_pending_theme()
        };
        Task::batch([appearance, self.sync_external(Duration::ZERO)])
    }

    fn draft_preferences(&self) -> DraftPreferences {
        DraftPreferences {
            base: self.saved.clone(),
            sources: self.draft.clone(),
            changes: PreferenceChanges {
                language: (self.draft_language != self.saved_language)
                    .then_some(self.draft_language),
                restore_mapping: (self.draft_restore_mapping != self.saved_restore_mapping)
                    .then_some(self.draft_restore_mapping),
            },
            removed_mappings: self
                .saved_mappings
                .keys()
                .filter(|id| !self.draft_mappings.contains_key(*id))
                .cloned()
                .collect(),
            theme: (self.draft_theme != self.saved_theme).then(|| self.draft_theme.clone()),
            session: self.theme.session.clone(),
            font: (self.draft_font != self.saved_font).then(|| self.draft_font.clone()),
        }
    }

    pub(in crate::ui) fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::RefreshTheme(generation) => {
                if generation == self.theme.generation() {
                    self.pending_refresh = Some(generation);
                    return self.refresh_pending_theme();
                }
            }
            Message::ThemeRefreshed(request, result) => {
                if request == self.theme_request && matches!(self.theme_load, ThemeLoad::Refresh) {
                    match result {
                        Ok(theme) => self.theme.update(*theme),
                        Err(error) => self.output.error(Category::Settings, error),
                    }
                    self.theme_load = ThemeLoad::Idle;
                    return self.refresh_pending_theme();
                }
            }
            Message::ThemeLoaded(request, result) => {
                if request == self.theme_request && !self.preferences.running() {
                    let (selection, theme) = if let Ok(appearance) = result {
                        self.apply_saved_font(appearance.font);
                        // 后台只上报读取失败，主题求值失败仍随字体一起返回。
                        let theme = appearance.theme.map_err(|error| {
                            self.output.error(Category::Settings, error);
                        });
                        (appearance.selection, theme.ok())
                    } else {
                        (None, None)
                    };
                    if let Some(theme) = theme {
                        if self.registry.is_some() && !self.theme_available(selection.as_ref()) {
                            return self.load_theme();
                        }
                        if self.draft_theme == self.saved_theme {
                            self.draft_theme = selection.clone();
                        }
                        self.theme.select(selection.as_ref(), *theme);
                        self.saved_theme = selection;
                    } else if self.theme.selection() != selection.as_ref() {
                        // 目标改变才回退。当前主题求值失败时保留外观和会话，等待下次通知。
                        self.theme.select(None, theme::Loaded::default());
                    }
                    self.theme_load = ThemeLoad::Idle;
                    return self.refresh_pending_theme();
                }
            }
            Message::MappingsLoaded(baseline, result) => {
                if self.preferences.running() || baseline != self.saved_mappings {
                    return Task::none();
                }
                match result {
                    Ok(mappings) => {
                        let mut draft = mappings.clone();
                        draft.retain(|id, _| {
                            find_by_path(&self.saved_mappings, id)
                                .is_none_or(|(saved, _)| self.draft_mappings.contains_key(saved))
                        });
                        self.saved_mappings = mappings;
                        self.draft_mappings = draft;
                    }
                    Err(error) => {
                        self.output.error(Category::Settings, error);
                    }
                }
                return Task::none();
            }
            Message::Saved(result) | Message::Reloaded(result) => {
                self.preferences.finish();
                let Ok(saved) = result else {
                    return self.sync_after_preferences();
                };
                let AppliedPreferences { core, appearance } = *saved;
                if let Some(settings) = core {
                    self.saved_mappings = settings.remembered_devices();
                    self.saved = settings.repositories.clone();
                    self.draft = settings.repositories;
                    self.saved_language = settings.language;
                    self.draft_language = settings.language;
                    self.saved_restore_mapping = settings.restore_mapping;
                    self.draft_restore_mapping = settings.restore_mapping;
                    self.draft_mappings = self.saved_mappings.clone();
                    padnorm_i18n::set_language(settings.language);
                }
                let theme = appearance.and_then(|appearance| {
                    self.apply_saved_font(appearance.font);
                    self.draft_font.clone_from(&self.saved_font);
                    appearance.theme.map(|theme| (appearance.selection, theme))
                });
                match theme {
                    Ok((selection, theme)) => {
                        self.saved_theme = selection.clone();
                        self.draft_theme = selection;
                        self.address.clear();
                        if self.theme_available(self.saved_theme.as_ref()) {
                            self.theme.select(self.saved_theme.as_ref(), *theme);
                        } else {
                            self.pending_appearance = true;
                        }
                    }
                    Err(error) => {
                        // 已保存的核心和字体改动继续生效，保留未应用的主题草稿。
                        self.output.error(Category::Settings, error);
                    }
                }
                return self.sync_after_preferences();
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
                let language_changed = settings.language != self.saved_language;
                // 更新已保存基线；未脏草稿跟随新值，脏草稿保留，不覆盖用户未保存修改。
                if self.draft_language == self.saved_language {
                    self.draft_language = settings.language;
                }
                self.saved_language = settings.language;
                if self.draft_restore_mapping == self.saved_restore_mapping {
                    self.draft_restore_mapping = settings.restore_mapping;
                }
                self.saved_restore_mapping = settings.restore_mapping;
                // 仓库按 url 三方合并：草稿改过的仓库优先，外部其它仓库改动保留，
                // 避免整份保留脏草稿导致保存时撤销外部对其它仓库的修改。
                self.draft =
                    Sources::merge_three_way(&self.saved, &self.draft, &settings.repositories);
                self.saved = settings.repositories;
                padnorm_i18n::set_language(self.saved_language);
                if language_changed {
                    if self.theme_loading() || self.theme.selection() != self.saved_theme.as_ref() {
                        return self.load_theme();
                    }
                    if self.theme.session.is_some() {
                        self.pending_refresh = Some(self.theme.generation());
                        return self.refresh_pending_theme();
                    }
                }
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
                        padnorm_core::integrations::errors::to_text(&error),
                    );
                }
            },
            Message::Remove(url) => {
                if let Err(error) = self.draft.remove(&url) {
                    self.output.error(
                        Category::Settings,
                        padnorm_core::integrations::errors::to_text(&error),
                    );
                }
            }
            Message::Toggle(url, enabled) => {
                if let Err(error) = self.draft.set_enabled(&url, enabled) {
                    self.output.error(
                        Category::Settings,
                        padnorm_core::integrations::errors::to_text(&error),
                    );
                }
            }
            Message::Defaults => {
                self.draft = Sources::default();
                self.draft_language = padnorm_core::settings::system_language();
                self.draft_theme = None;
                self.draft_font = None;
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
            Message::Font(font) => {
                self.draft_font = font;
            }
            Message::RestoreMapping(enabled) => {
                self.draft_restore_mapping = enabled;
            }
            Message::RemoveMapping(id) => {
                self.draft_mappings.retain(|key, _| !same_path(key, &id));
            }
            Message::Save => {
                let path = self.prepare_preferences();
                let gui_path = self.gui_path.clone();
                let language = self.saved_language;
                let draft = self.draft_preferences();
                return self.preferences.run(Work::Save, || {
                    background_task(
                        Background::Save(Category::Settings, self.output.clone()),
                        move |_| draft.save(&path, &gui_path, language).map(Box::new),
                        Message::Saved,
                    )
                });
            }
            Message::Reload => {
                let path = self.prepare_preferences();
                let gui_path = self.gui_path.clone();
                return self.preferences.run(Work::Reload, || {
                    background_task(
                        Background::Save(Category::Settings, self.output.clone()),
                        move |_| {
                            let core = Settings::reload_at(&path)?;
                            let appearance = GuiSettings::load_at(&gui_path)
                                .map(|gui| load_appearance(&gui_path, gui, core.language, None))
                                .map_err(|error| to_text(&error));
                            Ok(Box::new(AppliedPreferences {
                                core: Some(core),
                                appearance,
                            }))
                        },
                        Message::Reloaded,
                    )
                });
            }
        }
        Task::none()
    }
}

impl DraftPreferences {
    fn save(
        self,
        path: &Path,
        gui_path: &Path,
        language: Language,
    ) -> io::Result<AppliedPreferences> {
        let selection = self.theme.map(available_theme).transpose()?;
        let mut theme = theme::Loaded::default();
        let mut prepare_theme = |language| {
            if let Some(selection) = &selection {
                theme = theme::load(selection.as_ref(), language, None)?;
            }
            Ok(())
        };
        let core_changed = self.base != self.sources
            || self.changes.language.is_some()
            || self.changes.restore_mapping.is_some()
            || !self.removed_mappings.is_empty();
        let core = if core_changed {
            Some(Settings::save_preferences_at(
                path,
                &self.base,
                &self.sources,
                self.changes,
                &self.removed_mappings,
                |settings| prepare_theme(settings.language),
            )?)
        } else {
            prepare_theme(language)?;
            None
        };
        let language = core.as_ref().map_or(language, |settings| settings.language);
        let gui = if selection.is_some() || self.font.is_some() {
            // 核心写入已结束，GUI 文件基于其最新磁盘内容独立提交。
            GuiSettings::update_at(gui_path, |gui| {
                if let Some(selection) = &selection {
                    gui.theme = available_theme(selection.clone())?;
                    if &gui.theme != selection {
                        theme = theme::load(gui.theme.as_ref(), language, None)?;
                    }
                }
                if let Some(font) = self.font {
                    gui.font = font;
                }
                Ok(())
            })
        } else {
            GuiSettings::read_at(gui_path)
        };
        let appearance = gui
            .map(|gui| {
                let theme = if selection.is_some() {
                    Ok(theme)
                } else {
                    theme::load(gui.theme.as_ref(), language, self.session.as_ref())
                };
                applied_appearance(gui, theme)
            })
            .map_err(|error| to_text(&error));
        Ok(AppliedPreferences { core, appearance })
    }
}

fn available_theme(selection: Option<PluginItemRef>) -> io::Result<Option<PluginItemRef>> {
    let Some(selection) = selection else {
        return Ok(None);
    };
    Ok(padnorm_core::plugins::registry()?
        .has_theme(&selection)
        .then_some(selection))
}

fn load_appearance(
    path: &Path,
    mut gui: GuiSettings,
    language: Language,
    current: Option<&Arc<ThemeSession>>,
) -> Appearance {
    let theme = reconcile_theme(path, &mut gui, available_theme)
        .and_then(|()| theme::load(gui.theme.as_ref(), language, current));
    applied_appearance(gui, theme)
}

fn applied_appearance(gui: GuiSettings, theme: io::Result<theme::Loaded>) -> Appearance {
    Appearance {
        font: gui.font,
        selection: gui.theme,
        theme: theme.map(Box::new).map_err(|error| to_text(&error)),
    }
}

fn reconcile_theme(
    path: &Path,
    gui: &mut GuiSettings,
    available: impl Fn(Option<PluginItemRef>) -> io::Result<Option<PluginItemRef>>,
) -> io::Result<()> {
    if available(gui.theme.clone())? != gui.theme {
        // 插件停用或卸载后只清除已失效的选择，保留磁盘上新写入的有效主题。
        *gui = GuiSettings::update_at(path, |gui| {
            gui.theme = available(gui.theme.take())?;
            Ok(())
        })?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../../../tests/src/ui/pages/setting/state/page_test.rs"]
mod tests;
