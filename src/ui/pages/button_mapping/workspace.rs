//! 映射页面按型号保留草稿；基线统一取自共享 Catalog，刷新与配置列表不再归本模块。

use crate::i18n::message;
use std::collections::BTreeMap;

use iced::Element;
use iced::Fill;
use iced::Task;
use iced::widget::Space;
use iced::widget::container;

use super as button_mapping;
use crate::mapping::gamepad::device::models::DeviceDefinition;
use crate::mapping::gamepad::device::models::InputCapabilities;
use crate::plugins::Registry;
use crate::settings::catalog::Snapshot;
use crate::ui::catalog::Catalog;
use crate::ui::catalog::{self};
use crate::ui::controls;
use crate::ui::main_page;
use crate::ui::theme::Palette;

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
        self.pages
            .get(device)
            .map(|page| {
                page.save(catalog)
                    .map(move |message| Message::ButtonMapping(device, message))
            })
            .unwrap_or_else(Task::none)
    }

    pub(in crate::ui) fn selected_dirty(&self, catalog: &Catalog) -> bool {
        catalog
            .selected()
            .and_then(|id| catalog.snapshot(id).map(|base| self.dirty(id, base)))
            .unwrap_or(false)
    }

    pub(in crate::ui) fn apply_catalog(
        &mut self,
        catalog: &mut Catalog,
        message: catalog::Message,
    ) -> Task<catalog::Message> {
        let selected = catalog.selected();
        catalog.apply(message, self.selected_dirty(catalog), |old, baseline| {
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
        if catalog.busy()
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

    pub(in crate::ui) fn view<'a>(
        &'a self,
        palette: Palette,
        catalog: &'a Catalog,
        icons: &'a crate::ui::pages::plugin::ButtonIcons,
    ) -> Element<'a, Message> {
        if let Some((id, page)) = self
            .selected
            .and_then(|id| self.pages.get(id).map(|page| (id, page)))
            && let Some(baseline) = catalog.snapshot(id)
        {
            return page
                .view(palette, baseline, catalog.controls_busy(), icons)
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
            palette,
            container(controls::label(palette, text).color(palette.text)).center(Fill),
            palette.background,
        )
        .into()
    }

    pub(in crate::ui) fn properties<'a>(
        &'a self,
        palette: Palette,
        catalog: &'a Catalog,
        registry: &'a Registry,
        icons: &'a crate::ui::pages::plugin::ButtonIcons,
    ) -> Element<'a, Message> {
        if let Some((id, page)) = self
            .selected
            .and_then(|id| self.pages.get(id).map(|page| (id, page)))
            && let Some(baseline) = catalog.snapshot(id)
        {
            return page
                .properties(palette, baseline, catalog.controls_busy(), registry, icons)
                .map(move |message| Message::ButtonMapping(id, message));
        }
        Space::new().into()
    }
}

#[cfg(test)]
#[path = "../../../../tests/src/ui/pages/button_mapping/workspace_test.rs"]
mod tests;
