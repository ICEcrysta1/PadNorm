//! 切换主页面，协调共享 Catalog（配置基线权威）与映射草稿工作区。

use std::collections::BTreeMap;
use std::path::PathBuf;

use iced::Element;
use iced::Subscription;
use iced::Task;
use iced::widget::Space;

use super::catalog;
use super::catalog::Catalog;
use super::pages::button_mapping;
use super::pages::button_mapping::workspace;
use super::pages::plugin;
use super::pages::setting;
use crate::mapping::gamepad::device::models::DeviceDefinition;
use crate::plugins::runtime::PluginPhase;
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
}

#[derive(Debug, Clone)]
pub(super) enum Message {
    Catalog(catalog::Message),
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
            catalog: Catalog::new(directory.clone()),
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

    pub(super) fn load_theme(&mut self) -> Task<Message> {
        self.setting.load_theme().map(Message::Setting)
    }

    pub(super) fn navigate(&mut self, page: Page) -> Task<Message> {
        self.active = page;
        if matches!(page, Page::Setting | Page::Plugin) {
            self.setting.enter().map(Message::Setting)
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

    /// 选中映射页相对 Catalog 基线是否有未保存草稿。
    fn mapping_dirty(&self) -> bool {
        self.catalog
            .selected()
            .and_then(|device| {
                self.catalog
                    .snapshot(device)
                    .map(|baseline| self.mapping.dirty(device, baseline))
            })
            .unwrap_or(false)
    }

    pub(super) fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Plugin(plugin::Message::CheckUpdates) => {
                self.setting.refresh().map(Message::Setting)
            }
            Message::Plugin(message) => {
                let changed = matches!(&message, plugin::Message::Finished);
                let task = self.plugin.update(message).map(Message::Plugin);
                if changed {
                    Task::batch([task, self.load_theme()])
                } else {
                    task
                }
            }
            Message::Mapping(workspace::Message::ButtonMapping(
                device,
                button_mapping::Message::Save,
            )) => self
                .mapping
                .save(device, &mut self.catalog)
                .map(Message::Mapping),
            Message::Mapping(workspace::Message::ButtonMapping(
                device,
                button_mapping::Message::Saved(result),
            )) => {
                let mapping = self
                    .mapping
                    .update(
                        workspace::Message::ButtonMapping(
                            device,
                            button_mapping::Message::Saved(result.clone()),
                        ),
                        &self.catalog,
                        self.plugin.registry(),
                    )
                    .map(Message::Mapping);
                let catalog = self.update(Message::Catalog(catalog::Message::Written(result)));
                Task::batch([mapping, catalog])
            }
            Message::Mapping(message) => self
                .mapping
                .update(message, &self.catalog, self.plugin.registry())
                .map(Message::Mapping),
            Message::Catalog(catalog::Message::SettingsChanged(_)) => {
                // 全局设置外部变更交设置页应用语言主题并保留其草稿，不走配置基线同步。
                self.setting
                    .update(setting::Message::ExternalChanged)
                    .map(Message::Setting)
            }
            Message::Catalog(message) => {
                // 配置操作在草稿脏时忽略，避免覆盖未保存修改（沿用原映射页守卫）。
                let config_op = matches!(
                    &message,
                    catalog::Message::Activate(_)
                        | catalog::Message::ProfileAction(..)
                        | catalog::Message::NewProfile
                        | catalog::Message::ImportProfile
                        | catalog::Message::SubmitProfileName
                );
                if config_op && self.mapping_dirty() {
                    return Task::none();
                }
                // 任何成功基线到达（Loaded/Synced/Written）都幂等补建草稿页：
                // 首次 Loaded 失败后由 Synced 恢复时同样建页，避免主区卡在加载中。
                let affected = match &message {
                    catalog::Message::Loaded(device, _, Ok(_)) => Some(*device),
                    catalog::Message::Synced(device, _, _, _) => Some(*device),
                    catalog::Message::Written(Ok(saved)) => Some(saved.device.id),
                    // 导入成功内部递归 Written 激活导入配置，同样需同步草稿基线。
                    catalog::Message::Imported(Ok(Some(saved))) => Some(saved.device.id),
                    _ => None,
                };
                // 更新前快照旧基线，供草稿相对旧基线判脏与冲突比较。
                let old = affected.and_then(|device| self.catalog.snapshot(device).cloned());
                let task = self.catalog.update(message).map(Message::Catalog);
                if let Some(device) = affected
                    && let Some(baseline) = self.catalog.snapshot(device)
                {
                    // 仅为选中设备建页，避免启动即为所有型号栅格化 SVG 阻塞 UI 线程；
                    // 切换到其它设备时 Workspace::select 会在有基线时补建。
                    if self.catalog.selected() == Some(device) {
                        self.mapping
                            .ensure_page(device, baseline, self.catalog.directory());
                    }
                    // 仅已有旧基线时才同步草稿；首次建页草稿即新基线，无需同步。
                    if !self.catalog.busy()
                        && let Some(old) = old
                    {
                        self.mapping.sync_baseline(device, &old, baseline);
                    }
                }
                task
            }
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
            // 配置列表与基线刷新归 Catalog 订阅，跨页可见，不按活动页门控。
            self.catalog.subscription().map(Message::Catalog),
            if matches!(self.active, Page::Mapping | Page::Plugin) {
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
            Page::Mapping => self
                .mapping
                .view(&self.catalog, self.plugin.registry())
                .map(Message::Mapping),
            Page::Plugin => self
                .plugin
                .view(self.setting.catalog(), self.setting.refreshing())
                .map(Message::Plugin),
            Page::Setting => self.setting.view().map(Message::Setting),
        }
    }

    pub(super) fn properties(&self) -> Element<'_, Message> {
        match self.active {
            Page::Mapping => self
                .mapping
                .properties(&self.catalog, self.plugin.registry())
                .map(Message::Mapping),
            Page::Plugin => self
                .plugin
                .properties(self.setting.catalog())
                .map(Message::Plugin),
            Page::Setting => Space::new().into(),
        }
    }

    pub(super) fn profiles(&self) -> Element<'_, Message> {
        let Some(selected) = self.catalog.selected() else {
            return Space::new().into();
        };
        let dirty = self.mapping_dirty();
        let enabled = !self.catalog.busy() && !dirty && !self.catalog.profile_edit_active();
        self.catalog
            .profiles(selected, enabled, dirty)
            .map(Message::Catalog)
    }
}
