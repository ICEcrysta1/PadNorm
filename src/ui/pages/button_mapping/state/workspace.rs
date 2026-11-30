//! 映射页面按型号保留草稿；基线统一取自共享 Catalog，刷新与配置列表不再归本模块。

use std::collections::BTreeMap;

use iced::Task;

use super::super as button_mapping;
use crate::mapping::gamepad::device::models::DeviceDefinition;
use crate::mapping::gamepad::device::models::InputCapabilities;
use crate::plugins::Registry;
use crate::settings::catalog::Snapshot;
use crate::ui::catalog::Catalog;
use crate::ui::catalog::{self};
use crate::ui::pages::main_page;

#[derive(Clone)]
pub(in crate::ui) struct Workspace {
    pub(in crate::ui::pages::button_mapping) selected: Option<&'static str>,
    pub(in crate::ui::pages::button_mapping) pages: BTreeMap<&'static str, button_mapping::Page>,
    pub(in crate::ui::pages::button_mapping) unconfigured: bool,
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
            self.ensure_page(baseline);
        }
    }

    /// 首次基线加载完成后补建草稿页，不触碰已有草稿。
    pub(in crate::ui) fn ensure_page(&mut self, baseline: &Snapshot) {
        let device = baseline.device.id;
        let page = self
            .pages
            .entry(device)
            .or_insert_with(|| button_mapping::Page::new(baseline));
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

    pub(in crate::ui) fn save(
        &mut self,
        device: &'static str,
        catalog: &mut Catalog,
    ) -> Task<Message> {
        self.pages
            .get(device)
            .map(|page| {
                page.save(catalog)
                    .map(move |message| Message::ButtonMapping(device, message))
            })
            .unwrap_or_else(Task::none)
    }

    pub(in crate::ui) fn selected_dirty(&self) -> bool {
        self.selected.is_some_and(|id| self.dirty(id))
    }

    pub(in crate::ui) fn dirty(&self, device: &str) -> bool {
        self.pages
            .get(device)
            .is_some_and(button_mapping::Page::dirty)
    }

    pub(in crate::ui) fn apply_catalog(
        &mut self,
        catalog: &mut Catalog,
        message: catalog::Message,
    ) -> Task<catalog::Message> {
        let selected = catalog.selected();
        catalog.apply(message, self.selected_dirty(), |old, baseline| {
            let device = baseline.device.id;
            if selected == Some(device) {
                self.ensure_page(baseline);
            }
            if let Some(old) = old {
                self.sync_baseline(device, old, baseline);
            }
        })
    }

    pub(in crate::ui) fn update(
        &mut self,
        message: Message,
        catalog: &mut Catalog,
        registry: &Registry,
    ) -> Task<main_page::Message> {
        let Message::ButtonMapping(device, message) = message;
        if matches!(message, button_mapping::Message::Save) {
            return self.save(device, catalog).map(main_page::Message::Mapping);
        }
        if let button_mapping::Message::Saved(result) = &message {
            let result = result.clone();
            // 保存回执与目录基线在同一轮更新，避免中间帧看到两份配置。
            if let (Some(page), Some(baseline)) =
                (self.pages.get_mut(device), catalog.snapshot(device))
            {
                drop(page.update(message, baseline, registry));
            }
            return self
                .apply_catalog(catalog, catalog::Message::Written(result))
                .map(main_page::Message::Catalog);
        }
        if catalog.mapping_busy()
            && !matches!(
                message,
                button_mapping::Message::DiagramRequested(_)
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
                    .map(move |message| {
                        main_page::Message::Mapping(Message::ButtonMapping(device, message))
                    })
            })
            .unwrap_or_else(Task::none)
    }
}

#[cfg(test)]
#[path = "../../../../../tests/src/ui/pages/button_mapping/state/workspace_test.rs"]
mod tests;
