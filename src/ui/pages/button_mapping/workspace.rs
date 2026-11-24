//! 映射页面按型号保留草稿；基线统一取自共享 Catalog，刷新与配置列表不再归本模块。

use std::collections::BTreeMap;

use iced::widget::{Space, container};
use iced::{Element, Fill, Task};

use super as button_mapping;
use crate::mapping::gamepad::device::models::DeviceDefinition;
use crate::settings::catalog::Snapshot;
use crate::ui::{catalog::Catalog, controls, theme};

#[derive(Clone)]
pub(in crate::ui) struct Workspace {
    selected: Option<&'static str>,
    pages: BTreeMap<&'static str, button_mapping::Page>,
    unconfigured: bool,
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
        }
    }

    pub(in crate::ui) fn show_unconfigured(&mut self, show: bool) {
        self.unconfigured = show;
    }

    /// 选中型号时用 Catalog 已有基线立即建草稿页；基线尚未加载则等 Loaded 补建。
    pub(in crate::ui) fn select(
        &mut self,
        device: Option<&'static DeviceDefinition>,
        catalog: &Catalog,
    ) {
        self.selected = device.map(|device| device.id);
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
        self.pages.entry(device).or_insert_with(|| {
            button_mapping::Page::new(directory.to_path_buf(), baseline.device, baseline)
        });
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

    pub(in crate::ui) fn update(&mut self, message: Message, catalog: &Catalog) -> Task<Message> {
        // 异步保存携带型号标识；切换设备后仍交回原页面，避免串配置。
        match message {
            Message::ButtonMapping(device, message) => {
                let Some(baseline) = catalog.snapshot(device) else {
                    return Task::none();
                };
                self.pages
                    .get_mut(device)
                    .map(|page| {
                        page.update(message, baseline)
                            .map(move |message| Message::ButtonMapping(device, message))
                    })
                    .unwrap_or_else(Task::none)
            }
        }
    }

    pub(in crate::ui) fn view<'a>(&'a self, catalog: &'a Catalog) -> Element<'a, Message> {
        if let Some((id, page)) = self
            .selected
            .and_then(|id| self.pages.get(id).map(|page| (id, page)))
            && let Some(baseline) = catalog.snapshot(id)
        {
            return page
                .view(baseline)
                .map(move |message| Message::ButtonMapping(id, message));
        }
        controls::panel(
            container(
                controls::label(if self.selected.is_some() {
                    i18n!(mapping_loading)
                } else if self.unconfigured {
                    i18n!(device_sdl_unconfigured)
                } else {
                    i18n!(device_connect_hint)
                })
                .color(theme::text()),
            )
            .center(Fill),
            theme::background(),
        )
        .into()
    }

    pub(in crate::ui) fn properties<'a>(&'a self, catalog: &'a Catalog) -> Element<'a, Message> {
        if let Some((id, page)) = self
            .selected
            .and_then(|id| self.pages.get(id).map(|page| (id, page)))
            && let Some(baseline) = catalog.snapshot(id)
        {
            return page
                .properties(baseline)
                .map(move |message| Message::ButtonMapping(id, message));
        }
        Space::new().into()
    }
}

#[cfg(test)]
#[path = "../../../../tests/src/ui/pages/button_mapping/workspace_test.rs"]
mod tests;
