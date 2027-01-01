//! 设置草稿、磁盘基线及后台操作。

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use iced_controls::layout::Expansion;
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
use padnorm_theme::FontSizes;

use super::Message;
use super::Section;
use super::message::Appearance;
use super::message::AppliedPreferences;
use crate::ui::app::configuration::GuiSettings;
use crate::ui::app::task::Operation;
use crate::ui::app::task::background_task;
use crate::ui::app::task::next_retry_delay;
use crate::ui::app::theme;
use crate::ui::workspace::History;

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

#[derive(Clone, PartialEq)]
pub(in crate::ui::pages::setting) struct Preferences {
    pub(in crate::ui::pages::setting) sources: Sources,
    pub(in crate::ui::pages::setting) language: Language,
    pub(in crate::ui::pages::setting) theme: Option<PluginItemRef>,
    pub(in crate::ui::pages::setting) font: Option<String>,
    pub(in crate::ui::pages::setting) font_sizes: FontSizes,
    pub(in crate::ui::pages::setting) restore_mapping: bool,
    pub(in crate::ui::pages::setting) mappings: BTreeMap<String, String>,
}

struct DraftPreferences {
    base: Sources,
    sources: Sources,
    changes: PreferenceChanges,
    removed_mappings: BTreeSet<String>,
    theme: Option<Option<PluginItemRef>>,
    session: Option<Arc<ThemeSession>>,
    font: Option<Option<String>>,
    text_size: Option<u8>,
    caption_size: Option<u8>,
}

#[derive(Clone)]
pub(in crate::ui) struct Page {
    output: Output,
    path: PathBuf,
    gui_path: PathBuf,
    saved: Preferences,
    pub(in crate::ui::pages::setting) draft: Preferences,
    pub(in crate::ui::pages::setting) history: History<Preferences>,
    pub(in crate::ui::pages::setting) search: String,
    pub(in crate::ui::pages::setting) sections: BTreeMap<Section, Expansion>,
    pub(in crate::ui::pages::setting) registry: Option<Arc<Registry>>,
    theme_request: u64,
    theme_load: ThemeLoad,
    pending_refresh: Option<u64>,
    pub(in crate::ui) theme: theme::Runtime,
    pub(in crate::ui::pages::setting) address: String,
    preferences: Operation<Work>,
    external_sync: Operation,
    pending_external: bool,
    pending_appearance: bool,
}

impl Page {
    pub(in crate::ui) fn sources(&self) -> &Sources {
        &self.saved.sources
    }

    pub(in crate::ui::pages::setting) fn preference_work(&self) -> Option<&Work> {
        self.preferences.active()
    }

    pub(in crate::ui::pages::setting) fn draft_changed(&self) -> bool {
        self.draft != self.saved
    }

    fn edit(&mut self, change: impl FnOnce(&mut Self)) {
        let before = self.draft.clone();
        change(self);
        self.history.record(before, &self.draft, None);
    }

    // 外部基线变化后，旧快照会覆盖新数据。保留下来的本地改动可以一起撤销。
    fn reset_history(&mut self) {
        self.history.clear();
        if self.draft_changed() {
            self.history.record(self.saved.clone(), &self.draft, None);
        }
    }

    pub(in crate::ui) fn new(
        directory: PathBuf,
        settings: &Settings,
        gui: &GuiSettings,
        output: Output,
    ) -> Self {
        let mut theme = theme::Runtime::default();
        let font_sizes = gui.font_sizes();
        theme.set_font(gui.font.as_deref());
        theme.set_font_sizes(font_sizes);
        let saved = Preferences {
            sources: settings.repositories.clone(),
            language: settings.language,
            theme: gui.theme.clone(),
            font: gui.font.clone(),
            font_sizes,
            restore_mapping: settings.restore_mapping,
            mappings: settings.remembered_devices(),
        };
        Self {
            output,
            path: Settings::path_in(&directory),
            gui_path: GuiSettings::path_in(&directory),
            draft: saved.clone(),
            saved,
            history: History::default(),
            search: String::new(),
            sections: BTreeMap::new(),
            registry: None,
            theme_request: 0,
            theme_load: ThemeLoad::Idle,
            pending_refresh: None,
            theme,
            address: String::new(),
            preferences: Operation::default(),
            external_sync: Operation::default(),
            pending_external: false,
            pending_appearance: false,
        }
    }

    pub(in crate::ui) fn set_registry(&mut self, registry: Arc<Registry>) -> bool {
        self.registry = Some(registry);
        !self.theme_available(self.saved.theme.as_ref())
            || !self.theme_available(self.draft.theme.as_ref())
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
        self.apply_saved_typography(settings.font.clone(), settings.font_sizes());
        if settings.theme == self.saved.theme && !self.theme_loading() {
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
        let language = self.saved.language;
        self.theme_request += 1;
        self.theme_load = ThemeLoad::Refresh;
        let request = self.theme_request;
        background_task(
            Background::Refresh(Duration::ZERO),
            move || theme::refresh(session, language).map(Box::new),
            move |result| Message::ThemeRefreshed(request, result),
        )
    }

    fn apply_saved_typography(&mut self, font: Option<String>, sizes: FontSizes) {
        self.theme.set_font(font.as_deref());
        self.theme.set_font_sizes(sizes);
        if self.saved.font != font || self.saved.font_sizes != sizes {
            if self.draft.font == self.saved.font {
                self.draft.font.clone_from(&font);
            }
            if self.draft.font_sizes.text == self.saved.font_sizes.text {
                self.draft.font_sizes.text = sizes.text;
            }
            if self.draft.font_sizes.caption == self.saved.font_sizes.caption {
                self.draft.font_sizes.caption = sizes.caption;
            }
            self.saved.font = font;
            self.saved.font_sizes = sizes;
            self.reset_history();
        }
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
            let saved_missing = self.saved.theme.as_ref().is_some_and(missing);
            let draft_missing = self.draft.theme.as_ref().is_some_and(missing);
            if saved_missing {
                self.saved.theme = None;
                self.theme.select(None, theme::Loaded::default());
            }
            if draft_missing {
                self.draft.theme = None;
            }
            if saved_missing || draft_missing {
                self.reset_history();
            }
        }
        let gui_path = self.gui_path.clone();
        let language = self.saved.language;
        let session = self.theme.session.clone();
        background_task(
            Background::Save(Category::Settings, self.output.clone()),
            move || {
                let gui = read(&gui_path)?;
                Ok(load_appearance(&gui_path, gui, language, session.as_ref()))
            },
            move |result| Message::ThemeLoaded(request, result),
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
                move || Settings::current_at(&path).map(Box::new),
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
            base: self.saved.sources.clone(),
            sources: self.draft.sources.clone(),
            changes: PreferenceChanges {
                language: (self.draft.language != self.saved.language)
                    .then_some(self.draft.language),
                restore_mapping: (self.draft.restore_mapping != self.saved.restore_mapping)
                    .then_some(self.draft.restore_mapping),
            },
            removed_mappings: self
                .saved
                .mappings
                .keys()
                .filter(|id| !self.draft.mappings.contains_key(*id))
                .cloned()
                .collect(),
            theme: (self.draft.theme != self.saved.theme).then(|| self.draft.theme.clone()),
            session: self.theme.session.clone(),
            font: (self.draft.font != self.saved.font).then(|| self.draft.font.clone()),
            text_size: (self.draft.font_sizes.text != self.saved.font_sizes.text)
                .then_some(self.draft.font_sizes.text),
            caption_size: (self.draft.font_sizes.caption != self.saved.font_sizes.caption)
                .then_some(self.draft.font_sizes.caption),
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
                        self.apply_saved_typography(appearance.font, appearance.font_sizes);
                        // 后台只上报读取失败，主题求值失败仍随排版设置一起返回。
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
                        self.theme.select(selection.as_ref(), *theme);
                        if self.saved.theme != selection {
                            if self.draft.theme == self.saved.theme {
                                self.draft.theme = selection.clone();
                            }
                            self.saved.theme = selection;
                            self.reset_history();
                        }
                    } else if self.theme.selection() != selection.as_ref() {
                        // 目标改变才回退。当前主题求值失败时保留外观和会话，等待下次通知。
                        self.theme.select(None, theme::Loaded::default());
                    }
                    self.theme_load = ThemeLoad::Idle;
                    return self.refresh_pending_theme();
                }
            }
            Message::Applied(result) => {
                self.preferences.finish();
                let Ok(saved) = result else {
                    return self.sync_after_preferences();
                };
                let AppliedPreferences { core, appearance } = *saved;
                let applied = core.is_some() || appearance.is_ok();
                if let Some(settings) = core {
                    self.saved.mappings = settings.remembered_devices();
                    self.saved.sources = settings.repositories.clone();
                    self.draft.sources = settings.repositories;
                    self.saved.language = settings.language;
                    self.draft.language = settings.language;
                    self.saved.restore_mapping = settings.restore_mapping;
                    self.draft.restore_mapping = settings.restore_mapping;
                    self.draft.mappings = self.saved.mappings.clone();
                    padnorm_i18n::set_language(settings.language);
                }
                let theme = appearance.and_then(|appearance| {
                    self.apply_saved_typography(appearance.font, appearance.font_sizes);
                    self.draft.font.clone_from(&self.saved.font);
                    self.draft.font_sizes = self.saved.font_sizes;
                    appearance.theme.map(|theme| (appearance.selection, theme))
                });
                match theme {
                    Ok((selection, theme)) => {
                        self.saved.theme = selection.clone();
                        self.draft.theme = selection;
                        self.address.clear();
                        if self.theme_available(self.saved.theme.as_ref()) {
                            self.theme.select(self.saved.theme.as_ref(), *theme);
                        } else {
                            self.pending_appearance = true;
                        }
                    }
                    Err(error) => {
                        // 已保存的核心和排版改动继续生效，保留未应用的主题草稿。
                        self.output.error(Category::Settings, error);
                    }
                }
                if applied {
                    self.reset_history();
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
                    Ok(settings) => *settings,
                    Err(_) => {
                        self.pending_external = true;
                        return self.sync_external(next_retry_delay(delay));
                    }
                };
                let mappings = settings.remembered_devices();
                let mappings_changed = mappings != self.saved.mappings;
                let language_changed = settings.language != self.saved.language;
                if !language_changed && !mappings_changed
                    && settings.restore_mapping == self.saved.restore_mapping
                    && settings.repositories == self.saved.sources
                {
                    return Task::none();
                }
                // 更新已保存基线；未脏草稿跟随新值，脏草稿保留，不覆盖用户未保存修改。
                if self.draft.language == self.saved.language {
                    self.draft.language = settings.language;
                }
                self.saved.language = settings.language;
                if self.draft.restore_mapping == self.saved.restore_mapping {
                    self.draft.restore_mapping = settings.restore_mapping;
                }
                self.saved.restore_mapping = settings.restore_mapping;
                // 只保留草稿中显式移除的设备，路径别名沿用平台匹配规则。
                if mappings_changed {
                    let mut draft = mappings.clone();
                    draft.retain(|id, _| {
                        find_by_path(&self.saved.mappings, id)
                            .is_none_or(|(saved, _)| self.draft.mappings.contains_key(saved))
                    });
                    self.saved.mappings = mappings;
                    self.draft.mappings = draft;
                }
                // 仓库按 url 三方合并：草稿改过的仓库优先，外部其它仓库改动保留，
                // 避免整份保留脏草稿导致保存时撤销外部对其它仓库的修改。
                self.draft.sources = Sources::merge_three_way(
                    &self.saved.sources,
                    &self.draft.sources,
                    &settings.repositories,
                );
                self.saved.sources = settings.repositories;
                self.reset_history();
                if language_changed {
                    padnorm_i18n::set_language(self.saved.language);
                    if self.theme_loading() || self.theme.selection() != self.saved.theme.as_ref() {
                        return self.load_theme();
                    }
                    if self.theme.session.is_some() {
                        self.pending_refresh = Some(self.theme.generation());
                        return self.refresh_pending_theme();
                    }
                }
            }
            _ if self.preferences.running() => return Task::none(),
            Message::Search(query) => self.search = query,
            Message::ToggleSection(section) => {
                self.sections.entry(section).or_default().toggle();
            }
            Message::Undo => {
                self.history.undo(&mut self.draft);
            }
            Message::Redo => {
                self.history.redo(&mut self.draft);
            }
            Message::Address(value) => self.address = value,
            Message::Add => self.edit(|page| match page.draft.sources.add(&page.address) {
                Ok(()) => page.address.clear(),
                Err(error) => page.output.error(Category::Settings, to_text(&error)),
            }),
            Message::Remove(url) => self.edit(|page| {
                if let Err(error) = page.draft.sources.remove(&url) {
                    page.output.error(Category::Settings, to_text(&error));
                }
            }),
            Message::Toggle(url, enabled) => self.edit(|page| {
                if let Err(error) = page.draft.sources.set_enabled(&url, enabled) {
                    page.output.error(Category::Settings, to_text(&error));
                }
            }),
            Message::Language(language) => self.edit(|page| page.draft.language = language),
            Message::Theme(selection) => self.edit(|page| {
                page.draft.theme =
                    selection.filter(|selection| page.theme_available(Some(selection)));
            }),
            Message::Font(font) => self.edit(|page| page.draft.font = font),
            Message::TextSize(size) => self.edit(|page| page.draft.font_sizes.text = size),
            Message::CaptionSize(size) => self.edit(|page| page.draft.font_sizes.caption = size),
            Message::RestoreMapping(enabled) => {
                self.edit(|page| page.draft.restore_mapping = enabled)
            }
            Message::RemoveMapping(id) => self.edit(|page| {
                page.draft.mappings.retain(|key, _| !same_path(key, &id));
            }),
            Message::Save => {
                let path = self.prepare_preferences();
                let gui_path = self.gui_path.clone();
                let language = self.saved.language;
                let draft = self.draft_preferences();
                return self.preferences.run(Work::Save, || {
                    background_task(
                        Background::Save(Category::Settings, self.output.clone()),
                        move || draft.save(&path, &gui_path, language).map(Box::new),
                        Message::Applied,
                    )
                });
            }
            Message::Reload => {
                let path = self.prepare_preferences();
                let gui_path = self.gui_path.clone();
                return self.preferences.run(Work::Reload, || {
                    background_task(
                        Background::Save(Category::Settings, self.output.clone()),
                        move || {
                            let core = Settings::reload_at(&path)?;
                            let appearance = GuiSettings::load_at(&gui_path)
                                .map(|gui| load_appearance(&gui_path, gui, core.language, None))
                                .map_err(|error| to_text(&error));
                            Ok(Box::new(AppliedPreferences {
                                core: Some(core),
                                appearance,
                            }))
                        },
                        Message::Applied,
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
        let mut prepared = None;
        let mut prepare_theme = |language| {
            // 设备写入可能触发重新合并，语言未变时复用已求值的主题。
            if let Some(selection) = &selection
                && prepared.as_ref().is_none_or(|(lang, _)| *lang != language)
            {
                prepared = Some((language, theme::load(selection.as_ref(), language, None)?));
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
        let gui = if selection.is_some()
            || self.font.is_some()
            || self.text_size.is_some()
            || self.caption_size.is_some()
        {
            // 核心写入已结束，GUI 文件基于其最新磁盘内容独立提交。
            GuiSettings::update_at(gui_path, |gui| {
                if let Some(selection) = &selection {
                    gui.theme = available_theme(selection.clone())?;
                }
                if let Some(font) = self.font {
                    gui.font = font;
                }
                if let Some(size) = self.text_size {
                    gui.text_size = Some(size);
                }
                if let Some(size) = self.caption_size {
                    gui.caption_size = Some(size);
                }
                Ok(())
            })
        } else {
            GuiSettings::read_at(gui_path)
        };
        let appearance = gui
            .map(|gui| {
                let theme = match prepared {
                    Some((_, theme)) if selection.as_ref() == Some(&gui.theme) => Ok(theme),
                    _ => theme::load(gui.theme.as_ref(), language, self.session.as_ref()),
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
        font_sizes: gui.font_sizes(),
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
        *gui = GuiSettings::read_theme_at(path, available)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../../../tests/src/ui/pages/setting/state/page_test.rs"]
mod tests;
