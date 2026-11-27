//! 映射页面按型号保留草稿；基线统一取自共享 Catalog，刷新与配置列表不再归本模块。

use crate::i18n::message;
use std::collections::BTreeMap;
use std::sync::Arc;

use iced::Element;
use iced::Fill;
use iced::Task;
use iced::widget::Space;
use iced::widget::container;

use super as button_mapping;
use crate::mapping::gamepad::device::models::{DeviceDefinition, InputCapabilities};
use crate::plugins::Registry;
use crate::settings::catalog::Snapshot;
use crate::ui::catalog::Catalog;
use crate::ui::controls;
use crate::ui::theme;

#[derive(Clone)]
pub(in crate::ui) struct Workspace {
    selected: Option<&'static str>,
    pages: BTreeMap<&'static str, button_mapping::Page>,
    unconfigured: bool,
    capabilities: Option<InputCapabilities>,
}

#[derive(Debug, Clone)]
pub(in crate::ui) enum Message {
    ButtonMapping(&'static str, button_mapping::Message),
}

impl Workspace {
    pub(in crate::ui) fn new() -> Self {
        Self {
            selected: None,
            pages: BTreeMap::new(),
            unconfigured: false,
            capabilities: None,
        }
    }

    pub(in crate::ui) fn show_unconfigured(&mut self, show: bool) {
        self.unconfigured = show;
    }

    /// 选中型号时用 Catalog 已有基线立即建草稿页；基线尚未加载则等 Loaded 补建。
    pub(in crate::ui) fn select(
        &mut self,
        device: Option<&'static DeviceDefinition>,
        capabilities: Option<InputCapabilities>,
        catalog: &Catalog,
    ) {
        self.selected = device.map(|device| device.id);
        self.capabilities = capabilities;
        if let Some(device) = device
            && let Some(baseline) = catalog.snapshot(device.id)
        {
            self.ensure_page(device.id, baseline, catalog.directory());
        }
    }

    /// 首次基线加载完成后补建草稿页，不触碰已有草稿。
    pub(in crate::ui) fn ensure_page(
        &mut self,
        device: &'static str,
        baseline: &Snapshot,
        directory: &std::path::Path,
    ) {
        let page = self.pages.entry(device).or_insert_with(|| {
            button_mapping::Page::new(directory.to_path_buf(), baseline.device, baseline)
        });
        if self.selected == Some(device) {
            page.set_capabilities(self.capabilities);
        }
    }

    /// 基线刷新后同步对应草稿（相对旧基线未脏则跟随，脏则报外部修改）。
    pub(in crate::ui) fn sync_baseline(&mut self, device: &str, old: &Snapshot, new: &Snapshot) {
        if let Some(page) = self.pages.get_mut(device) {
            page.sync_baseline(old, new);
        }
    }

    pub(in crate::ui) fn dirty(&self, device: &str, baseline: &Snapshot) -> bool {
        self.pages
            .get(device)
            .is_some_and(|page| page.dirty(baseline))
    }

    pub(in crate::ui) fn save(
        &mut self,
        device: &'static str,
        catalog: &mut Catalog,
    ) -> Task<Message> {
        if catalog.busy() {
            return Task::none();
        }
        if let Some(baseline) = catalog.snapshot(device)
            && let Some(page) = self.pages.get(device)
            && let Some(task) = page.save(baseline)
        {
            catalog.begin_mapping_save(device);
            return task.map(move |message| Message::ButtonMapping(device, message));
        }
        Task::none()
    }

    pub(in crate::ui) fn update(
        &mut self,
        message: Message,
        catalog: &Catalog,
        registry: &Registry,
    ) -> Task<Message> {
        // 异步保存携带型号标识；切换设备后仍交回原页面，避免串配置。
        match message {
            Message::ButtonMapping(device, message) => {
                // 配置操作在途时禁用映射编辑（Saved 完成除外），沿用拆分前的共享 busy 守卫：
                // 配置操作不能在草稿脏时发起，编辑又在此期间被禁，草稿遂保持干净，
                // sync_baseline 跟随新基线而不会把应用内激活/导入误判为外部冲突。
                if catalog.busy()
                    && !matches!(
                        message,
                        button_mapping::Message::Saved(_)
                            | button_mapping::Message::DiagramRequested(_)
                            | button_mapping::Message::DiagramReady(_)
                    )
                {
                    return Task::none();
                }
                let Some(baseline) = catalog.snapshot(device) else {
                    return Task::none();
                };
                self.pages
                    .get_mut(device)
                    .map(|page| {
                        page.update(message, baseline, registry)
                            .map(move |message| Message::ButtonMapping(device, message))
                    })
                    .unwrap_or_else(Task::none)
            }
        }
    }

    pub(in crate::ui) fn view<'a>(
        &'a self,
        catalog: &'a Catalog,
        registry: &'a Arc<Registry>,
    ) -> Element<'a, Message> {
        if let Some((id, page)) = self
            .selected
            .and_then(|id| self.pages.get(id).map(|page| (id, page)))
            && let Some(baseline) = catalog.snapshot(id)
        {
            return page
                .view(baseline, catalog.busy(), registry)
                .map(move |message| Message::ButtonMapping(id, message));
        }
        // 选中但无快照时显示加载中；加载失败经 messages 原生弹窗，不再内联报错。
        let text = if self.selected.is_some() {
            message::mapping_loading()
        } else if self.unconfigured {
            message::device_sdl_unconfigured()
        } else {
            message::device_connect_hint()
        };
        controls::panel(
            container(controls::label(text).color(theme::text())).center(Fill),
            theme::background(),
        )
        .into()
    }

    pub(in crate::ui) fn properties<'a>(
        &'a self,
        catalog: &'a Catalog,
        registry: &'a Arc<Registry>,
    ) -> Element<'a, Message> {
        if let Some((id, page)) = self
            .selected
            .and_then(|id| self.pages.get(id).map(|page| (id, page)))
            && let Some(baseline) = catalog.snapshot(id)
        {
            return page
                .properties(baseline, catalog.busy(), registry)
                .map(move |message| Message::ButtonMapping(id, message));
        }
        Space::new().into()
    }
}

#[cfg(test)]
#[path = "../../../../tests/src/ui/pages/button_mapping/workspace_test.rs"]
mod tests;
