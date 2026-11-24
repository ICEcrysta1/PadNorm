//! 切换主页面，并将映射页面的任务与视图交回所属模块。

use std::path::PathBuf;

use iced::widget::Space;
use iced::{Element, Subscription, Task};

use super::pages::{button_mapping::workspace, plugin, setting};
use crate::mapping::gamepad::device::models::DeviceDefinition;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    Mapping,
    Plugin,
    Setting,
}

#[derive(Clone)]
pub(super) struct MainPage {
    pub(super) active: Page,
    mapping: workspace::Workspace,
    plugin: plugin::Page,
    setting: setting::Page,
}

#[derive(Debug, Clone)]
pub(super) enum Message {
    Mapping(workspace::Message),
    Plugin(plugin::Message),
    Setting(setting::Message),
}

impl MainPage {
    pub(super) fn new(
        directory: PathBuf,
        commands: std::sync::mpsc::Sender<crate::mapping::gamepad::Command>,
        wake: crate::plugins::runtime::Wake,
        repositories: crate::plugins::repository::Sources,
        restore_mapping: bool,
        selected_theme: Option<padnorm_plugin_api::ControlId>,
    ) -> Self {
        Self {
            active: Page::Mapping,
            setting: setting::Page::new(
                directory.join("settings.yaml"),
                repositories,
                restore_mapping,
                selected_theme,
            ),
            mapping: workspace::Workspace::new(directory),
            plugin: plugin::Page::new(commands, wake),
        }
    }

    pub(super) fn load_theme(&mut self) -> Task<Message> {
        self.setting.load_theme().map(Message::Setting)
    }

    pub(super) fn navigate(&mut self, page: Page) -> Task<Message> {
        self.active = page;
        if matches!(page, Page::Setting | Page::Plugin) {
            self.setting.enter().map(Message::Setting)
        } else {
            self.mapping.refresh().map(Message::Mapping)
        }
    }

    pub(super) fn status(&mut self, status: &crate::mapping::gamepad::Status) -> Task<Message> {
        self.plugin.status(status);
        self.setting.status(status).map(Message::Setting)
    }

    pub(super) fn select(
        &mut self,
        device: Option<&'static DeviceDefinition>,
        connected: bool,
    ) -> Task<Message> {
        self.plugin.select_device(device);
        self.mapping
            .show_unconfigured(connected && device.is_none());
        self.mapping.select(device).map(Message::Mapping)
    }

    pub(super) fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Plugin(plugin::Message::CheckUpdates) => {
                self.setting.refresh().map(Message::Setting)
            }
            Message::Plugin(message) => {
                let changed = matches!(&message, plugin::Message::Finished(_));
                let task = self.plugin.update(message).map(Message::Plugin);
                if changed {
                    Task::batch([task, self.load_theme()])
                } else {
                    task
                }
            }
            Message::Mapping(message) => self.mapping.update(message).map(Message::Mapping),
            Message::Setting(message) => {
                let refreshed = matches!(
                    &message,
                    setting::Message::Refreshed(..) | setting::Message::CatalogUpdated(..)
                );
                let task = self.setting.update(message).map(Message::Setting);
                if refreshed {
                    self.plugin.refresh_catalog(self.setting.catalog());
                }
                task
            }
        }
    }

    pub(super) fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            // 映射订阅刷新的是左侧跨页可见的配置列表（saved 基线），不能按活动页门控。
            self.mapping.subscription().map(Message::Mapping),
            if self.active == Page::Plugin {
                self.plugin.subscription().map(Message::Plugin)
            } else {
                Subscription::none()
            },
            if self.active == Page::Setting {
                self.setting.subscription().map(Message::Setting)
            } else {
                Subscription::none()
            },
        ])
    }

    pub(super) fn view(&self) -> Element<'_, Message> {
        match self.active {
            Page::Mapping => self.mapping.view().map(Message::Mapping),
            Page::Plugin => self
                .plugin
                .view(self.setting.catalog(), self.setting.refreshing())
                .map(Message::Plugin),
            Page::Setting => self.setting.view().map(Message::Setting),
        }
    }

    pub(super) fn properties(&self) -> Element<'_, Message> {
        match self.active {
            Page::Mapping => self.mapping.properties().map(Message::Mapping),
            Page::Plugin => self
                .plugin
                .properties(self.setting.catalog())
                .map(Message::Plugin),
            Page::Setting => Space::new().into(),
        }
    }

    pub(super) fn profiles(&self) -> Element<'_, Message> {
        self.mapping.profiles().map(Message::Mapping)
    }
}
