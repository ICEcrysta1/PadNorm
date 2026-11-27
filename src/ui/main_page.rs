//! 切换主页面，协调共享 Catalog（配置基线权威）与映射草稿工作区。

use std::collections::BTreeMap;
use std::path::PathBuf;

use iced::Element;
use iced::Subscription;
use iced::Task;
use iced::widget::Space;

use super::Operation;
use super::background_task;
use super::catalog;
use super::catalog::Catalog;
use super::pages::button_mapping::workspace;
use super::pages::plugin;
use super::pages::setting;
use crate::mapping::gamepad::device::models::DeviceDefinition;
use crate::messages::Category;
use crate::plugins::repository::Sources;
use crate::plugins::repository::Update;
use crate::plugins::repository::{self};
use crate::plugins::runtime::PluginPhase;
use crate::settings::file::Background;
use padnorm_plugin_api::Diagnostic;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    Mapping,
    Plugin,
    Setting,
}

#[derive(Clone)]
pub(super) struct MainPage {
    pub(super) active: Page,
    catalog: Catalog,
    mapping: workspace::Workspace,
    plugin: plugin::Page,
    setting: setting::Page,
    online: OnlineCatalog,
}

#[derive(Debug, Clone)]
pub(super) enum Message {
    Catalog(catalog::Message),
    Mapping(workspace::Message),
    Plugin(plugin::Message),
    Setting(setting::Message),
    RefreshRepositories,
    RepositoryUpdated(Sources, Update),
    RepositoriesRefreshed(Sources, Result<repository::Catalog, String>),
}

/// 两个页面共用的在线仓库目录及正在进行的刷新。
#[derive(Clone)]
struct OnlineCatalog {
    sources: Sources,
    catalog: repository::Catalog,
    refresh: Operation,
}

impl OnlineCatalog {
    fn new(sources: Sources) -> Self {
        Self {
            sources,
            catalog: repository::Catalog::default(),
            refresh: Operation::default(),
        }
    }

    fn update_sources(&mut self, sources: &Sources) -> bool {
        if &self.sources == sources {
            return false;
        }
        self.sources = sources.clone();
        let active = sources.list();
        self.catalog
            .indexes
            .retain(|index| index.source.enabled && active.contains(&index.source));
        true
    }

    fn refresh(&mut self) -> Task<Message> {
        self.refresh.run((), || {
            let sources = self.sources.clone();
            let request = sources.clone();
            let mut catalog = self.catalog.clone();
            background_task(
                Background::Detached,
                move |publish| {
                    catalog.refresh(&request.list(), |update| {
                        publish(Message::RepositoryUpdated(request.clone(), update));
                    });
                    Ok(catalog)
                },
                move |result| Message::RepositoriesRefreshed(sources, result),
            )
        })
    }

    fn apply(&mut self, sources: &Sources, update: Update) -> bool {
        if sources != &self.sources {
            return false;
        }
        self.catalog.update(update);
        let order = self.sources.list();
        self.catalog
            .indexes
            .sort_by_key(|index| order.iter().position(|source| source == &index.source));
        true
    }

    fn complete(
        &mut self,
        sources: Sources,
        result: Result<repository::Catalog, String>,
    ) -> (Task<Message>, bool) {
        self.refresh.finish();
        if sources != self.sources {
            return (self.refresh(), false);
        }
        match result {
            Ok(catalog) => {
                self.catalog = catalog;
                (Task::none(), true)
            }
            Err(error) => {
                crate::messages::error(Category::Settings, error);
                (Task::none(), false)
            }
        }
    }
}

impl MainPage {
    pub(super) fn new(
        directory: PathBuf,
        commands: std::sync::mpsc::Sender<crate::mapping::gamepad::Command>,
        wake: crate::plugins::runtime::Wake,
        repositories: crate::plugins::repository::Sources,
        restore_mapping: bool,
        selected_theme: Option<padnorm_plugin_api::ControlId>,
        catalog_feed: crate::settings::catalog::CatalogFeed,
    ) -> Self {
        Self {
            active: Page::Mapping,
            catalog: Catalog::new(directory.clone(), catalog_feed),
            online: OnlineCatalog::new(repositories.clone()),
            setting: setting::Page::new(
                directory.join("settings.yaml"),
                repositories,
                restore_mapping,
                selected_theme,
            ),
            mapping: workspace::Workspace::new(),
            plugin: plugin::Page::new(commands, wake),
        }
    }

    pub(super) fn palette(&self) -> super::theme::Palette {
        self.setting.palette
    }

    pub(super) fn load_theme(&mut self) -> Task<Message> {
        self.setting.load_theme().map(Message::Setting)
    }

    pub(super) fn navigate(&mut self, page: Page) -> Task<Message> {
        self.active = page;
        if matches!(page, Page::Setting | Page::Plugin) {
            let refresh = if self.online.catalog.indexes.is_empty() {
                self.online.refresh()
            } else {
                Task::none()
            };
            Task::batch([refresh, self.setting.enter().map(Message::Setting)])
        } else {
            // 映射基线刷新归 Catalog 订阅，切回映射页无需额外读盘。
            Task::none()
        }
    }

    pub(super) fn status(
        &mut self,
        remembered_devices: &BTreeMap<String, String>,
        phases: Option<BTreeMap<String, PluginPhase>>,
        diagnostics: Option<Vec<Diagnostic>>,
    ) -> Task<Message> {
        self.plugin.status(phases, diagnostics);
        self.setting
            .status(remembered_devices)
            .map(Message::Setting)
    }

    pub(super) fn select(
        &mut self,
        device: Option<&'static DeviceDefinition>,
        connected: Option<&crate::mapping::gamepad::DeviceStatus>,
    ) -> Task<Message> {
        self.plugin.select_device(connected);
        self.mapping
            .show_unconfigured(connected.is_some() && device.is_none());
        self.mapping.select(
            device,
            connected.map(|device| device.info.capabilities),
            &self.catalog,
        );
        self.catalog.select(device).map(Message::Catalog)
    }

    /// 当前选中型号（与左侧栏选区联动），供回归观察 Window 同步。
    #[cfg(test)]
    pub(super) fn selected(&self) -> Option<&'static str> {
        self.catalog.selected()
    }

    pub(super) fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::RefreshRepositories => self.online.refresh(),
            Message::RepositoryUpdated(sources, update) => {
                if self.online.apply(&sources, update) {
                    self.plugin.refresh_catalog(&self.online.catalog);
                }
                Task::none()
            }
            Message::RepositoriesRefreshed(sources, result) => {
                let (task, applied) = self.online.complete(sources, result);
                if applied {
                    self.plugin.refresh_catalog(&self.online.catalog);
                }
                task
            }
            Message::Plugin(message) => {
                let mut registry_operation_finished = false;
                let task = self
                    .plugin
                    .update(message, &mut registry_operation_finished)
                    .map(Message::Plugin);
                if registry_operation_finished {
                    Task::batch([task, self.load_theme()])
                } else {
                    task
                }
            }
            Message::Mapping(message) => {
                self.mapping
                    .update(message, &mut self.catalog, self.plugin.registry())
            }
            Message::Catalog(message) => self
                .mapping
                .apply_catalog(&mut self.catalog, message)
                .map(Message::Catalog),
            Message::Setting(message) => {
                let task = self.setting.update(message).map(Message::Setting);
                if self.online.update_sources(self.setting.sources()) {
                    self.plugin.refresh_catalog(&self.online.catalog);
                    Task::batch([task, self.online.refresh()])
                } else {
                    task
                }
            }
        }
    }

    pub(super) fn observations(&self) -> Subscription<catalog::Observed> {
        self.catalog.subscription()
    }

    pub(super) fn settings_changed(&mut self) -> Task<Message> {
        self.update(Message::Setting(setting::Message::ExternalChanged))
    }

    pub(super) fn subscription(&self) -> Subscription<Message> {
        if matches!(self.active, Page::Mapping | Page::Plugin) {
            self.plugin.subscription().map(Message::Plugin)
        } else {
            Subscription::none()
        }
    }

    pub(super) fn view(&self) -> Element<'_, Message> {
        let palette = self.palette();
        match self.active {
            Page::Mapping => self
                .mapping
                .view(palette, &self.catalog, &self.plugin.button_icons)
                .map(Message::Mapping),
            Page::Plugin => {
                self.plugin
                    .view(palette, &self.online.catalog, self.online.refresh.running())
            }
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

    pub(super) fn properties(&self) -> Element<'_, Message> {
        let palette = self.palette();
        match self.active {
            Page::Mapping => self
                .mapping
                .properties(
                    palette,
                    &self.catalog,
                    self.plugin.registry(),
                    &self.plugin.button_icons,
                )
                .map(Message::Mapping),
            Page::Plugin => self
                .plugin
                .properties(palette, &self.online.catalog)
                .map(Message::Plugin),
            Page::Setting => Space::new().into(),
        }
    }

    pub(super) fn profiles(&self) -> Element<'_, Message> {
        let palette = self.palette();
        let Some(selected) = self.catalog.selected() else {
            return Space::new().into();
        };
        let dirty = self.mapping.selected_dirty(&self.catalog);
        let enabled =
            !self.catalog.controls_busy() && !dirty && !self.catalog.profile_edit_active();
        self.catalog
            .profiles(palette, selected, enabled, dirty)
            .map(Message::Catalog)
    }
}

#[cfg(test)]
#[path = "../../tests/src/ui/main_page_test.rs"]
mod tests;
