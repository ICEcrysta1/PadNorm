//! 页面导航、共享数据更新与跨页面联动。

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::Instant;

use iced_controls::Element;
use iced_controls::layout::space;
use iced_controls::render::image;
use iced_controls::runtime::Subscription;
use iced_controls::runtime::Task;
use padnorm_core::files::catalog::Snapshot;
use padnorm_core::integrations::output::Output;
use padnorm_core::mapping::gamepad::models::DeviceDefinition;
use padnorm_core::plugins::PluginPhase;
use padnorm_core::plugins::repository;
use padnorm_core::plugins::repository::Sources;
use padnorm_core::plugins::repository::Update;
use padnorm_core::settings::Settings;
use padnorm_message::Text;

use super::repositories::OnlineCatalog;
use crate::ui::app::configuration::GuiSettings;
use crate::ui::app::theme;
use crate::ui::app::theme::Palette;
use crate::ui::pages::catalog;
use crate::ui::pages::catalog::Catalog;
use crate::ui::pages::mapping::other_config_view;
use crate::ui::pages::mapping::workspace;
use crate::ui::pages::plugin;
use crate::ui::pages::setting;
use crate::ui::workspace::View;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) enum Page {
    Mapping,
    OtherConfig,
    Plugin,
    Setting,
}

#[derive(Clone)]
pub(in crate::ui) struct Pages {
    pub(in crate::ui) active: Page,
    back: Vec<Page>,
    forward: Vec<Page>,
    catalog: Catalog,
    mapping: workspace::Workspace,
    plugin: plugin::Page,
    setting: setting::Page,
    online: OnlineCatalog,
}

#[derive(Debug, Clone)]
pub(in crate::ui) enum Message {
    Back,
    Forward,
    EndEdit,
    Mapping(workspace::Message),
    Plugin(plugin::Message),
    Setting(setting::Message),
    RepositoryUpdated(Sources, Update),
    RepositoryLogo(Sources, String, repository::Release, image::Handle),
    RepositoriesRefreshed(Sources, Result<repository::Catalog, Text>),
}

impl Pages {
    pub(in crate::ui) fn new(
        directory: PathBuf,
        commands: std::sync::mpsc::Sender<padnorm_core::mapping::gamepad::Command>,
        wake: padnorm_platform::wait::Wake,
        settings: &Settings,
        gui: &GuiSettings,
        revision: Arc<AtomicU64>,
        output: &Output,
    ) -> Self {
        Self {
            active: Page::Mapping,
            back: Vec::new(),
            forward: Vec::new(),
            catalog: Catalog::new(directory.clone(), revision, output.clone()),
            online: OnlineCatalog::new(settings.repositories.clone(), output.clone()),
            setting: setting::Page::new(
                directory,
                settings.repositories.clone(),
                settings.language,
                settings.restore_mapping,
                gui,
                output.clone(),
            ),
            mapping: workspace::Workspace::new(output.clone()),
            plugin: plugin::Page::new(commands, wake, output.clone()),
        }
    }

    pub(in crate::ui) fn theme(&self) -> &theme::Runtime {
        &self.setting.theme
    }

    pub(in crate::ui) fn load_theme(&mut self) -> Task<Message> {
        self.setting.load_theme().map(Message::Setting)
    }

    pub(in crate::ui) fn theme_loading(&self) -> bool {
        self.setting.theme_loading()
    }

    pub(in crate::ui) fn navigate(&mut self, page: Page) -> Task<Message> {
        if self.active != page {
            self.back.push(self.active);
            self.forward.clear();
        }
        self.show(page)
    }

    pub(in crate::ui) fn history(&self) -> [Option<Message>; 2] {
        [
            self.back.last().map(|_| Message::Back),
            self.forward.last().map(|_| Message::Forward),
        ]
    }

    fn show(&mut self, page: Page) -> Task<Message> {
        self.active = page;
        if matches!(page, Page::Setting | Page::Plugin) {
            let refresh = if self.online.catalog.indexes.is_empty() {
                self.online.refresh(self.plugin.online_logos())
            } else {
                Task::none()
            };
            if page == Page::Setting {
                Task::batch([refresh, self.setting.load_mappings().map(Message::Setting)])
            } else {
                refresh
            }
        } else {
            // 映射基线由统一显示事件更新，切回映射页无需额外读盘。
            Task::none()
        }
    }

    pub(in crate::ui) fn status(
        &mut self,
        remembered_devices: &BTreeMap<String, String>,
        phases: Option<BTreeMap<String, PluginPhase>>,
        diagnostics: Option<Vec<padnorm_core::plugins::Diagnostic>>,
    ) -> Task<Message> {
        self.plugin.status(phases, diagnostics);
        self.setting
            .status(remembered_devices)
            .map(Message::Setting)
    }

    pub(in crate::ui) fn select(
        &mut self,
        device: Option<&'static DeviceDefinition>,
        connected: Option<&padnorm_core::mapping::gamepad::DeviceStatus>,
    ) -> Task<Message> {
        let capabilities = device.map(|model| {
            connected.map_or_else(|| model.input_capabilities(), |pad| pad.info.capabilities)
        });
        self.plugin.device = device.zip(capabilities);
        self.mapping.select(device, capabilities, &self.catalog);
        self.catalog
            .select(device)
            .map(|message| Message::Mapping(workspace::Message::Catalog(message)))
    }

    pub(in crate::ui) fn sync_profile(
        &mut self,
        id: &'static str,
        revision: u64,
        started: Instant,
        snapshot: Arc<Snapshot>,
    ) -> Task<Message> {
        self.update(Message::Mapping(workspace::Message::Catalog(
            catalog::Message::Synced(id, revision, started, snapshot),
        )))
    }

    pub(in crate::ui) fn theme_subscription(&self) -> Subscription<Message> {
        self.theme()
            .subscription()
            .map(|generation| Message::Setting(setting::Message::RefreshTheme(generation)))
    }

    pub(in crate::ui) fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::EndEdit => {
                match self.active {
                    Page::Mapping | Page::OtherConfig => self.mapping.end_edit(),
                    Page::Plugin => self.plugin.end_edit(),
                    Page::Setting => {}
                }
                Task::none()
            }
            Message::Back | Message::Forward => {
                let (from, to) = if matches!(message, Message::Back) {
                    (&mut self.back, &mut self.forward)
                } else {
                    (&mut self.forward, &mut self.back)
                };
                let Some(page) = from.pop() else {
                    return Task::none();
                };
                to.push(self.active);
                self.show(page)
            }
            Message::RepositoryUpdated(sources, update) => {
                if self.online.apply(&sources, update) {
                    self.plugin.refresh_catalog(&self.online.catalog);
                }
                Task::none()
            }
            Message::RepositoryLogo(sources, source, release, logo) => {
                if self.online.accepts_logo(&sources, &source, &release) {
                    self.plugin.set_online_logo(release, logo);
                }
                Task::none()
            }
            Message::RepositoriesRefreshed(sources, result) => {
                let (task, applied) =
                    self.online
                        .complete(sources, result, self.plugin.online_logos());
                if applied {
                    self.plugin.refresh_catalog(&self.online.catalog);
                }
                task
            }
            Message::Plugin(plugin::Message::RefreshOnline) => {
                self.online.refresh(self.plugin.online_logos())
            }
            Message::Plugin(message) => {
                let registry_operation_finished = matches!(message, plugin::Message::Finished);
                let task = self.plugin.update(message).map(Message::Plugin);
                if registry_operation_finished {
                    Task::batch([task, self.load_theme()])
                } else {
                    task
                }
            }
            Message::Mapping(message) => self
                .mapping
                .update(message, &mut self.catalog, self.plugin.registry())
                .map(Message::Mapping),
            Message::Setting(message) => {
                let task = self.setting.update(message).map(Message::Setting);
                if self.online.update_sources(self.setting.sources()) {
                    self.plugin.refresh_catalog(&self.online.catalog);
                    Task::batch([task, self.online.refresh(self.plugin.online_logos())])
                } else {
                    task
                }
            }
        }
    }

    pub(in crate::ui) fn settings_changed(&mut self) -> Task<Message> {
        self.update(Message::Setting(setting::Message::ExternalChanged))
    }

    pub(in crate::ui) fn gui_settings_changed(&mut self, settings: &GuiSettings) -> Task<Message> {
        self.setting
            .gui_settings_changed(settings)
            .map(Message::Setting)
    }

    pub(in crate::ui) fn set_registry(
        &mut self,
        registry: Arc<padnorm_core::plugins::Registry>,
    ) -> Task<Message> {
        let refresh_theme = self.setting.set_registry(registry.clone());
        let plugins = self.plugin.set_registry(registry).map(Message::Plugin);
        if refresh_theme {
            Task::batch([plugins, self.load_theme()])
        } else {
            plugins
        }
    }

    pub(in crate::ui) fn view(&self, palette: Palette) -> View<'_, Message> {
        match self.active {
            Page::Mapping => self
                .mapping
                .view(
                    palette,
                    &self.catalog,
                    self.plugin.registry(),
                    &self.plugin.button_icons,
                )
                .map(Message::Mapping),
            Page::OtherConfig => {
                other_config_view(palette, &self.mapping, &self.catalog).map(Message::Mapping)
            }
            Page::Plugin => self
                .plugin
                .view(palette, &self.online.catalog, self.online.refresh.running())
                .map(Message::Plugin),
            Page::Setting => self
                .setting
                .view(
                    palette,
                    &self.online.catalog,
                    self.online.refresh.running(),
                    self.plugin.registry(),
                )
                .map(Message::Setting),
        }
    }

    pub(in crate::ui) fn profiles(&self, palette: Palette) -> Element<'_, Message> {
        let Some(selected) = self.catalog.selected() else {
            return space().into();
        };
        let dirty = self.mapping.selected_dirty();
        self.catalog
            .profiles(palette, selected, dirty)
            .map(|message| Message::Mapping(workspace::Message::Catalog(message)))
    }
}

#[cfg(test)]
#[path = "../../../../tests/src/ui/pages/router/state_test.rs"]
mod tests;
