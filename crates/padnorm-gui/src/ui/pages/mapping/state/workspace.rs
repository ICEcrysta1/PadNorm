//! 映射工作区按型号保留草稿，协调配置目录的写入与基线同步。

use std::collections::BTreeMap;

use iced_controls::runtime::Task;
use padnorm_core::files::catalog::Snapshot;
use padnorm_core::integrations::output::Output;
use padnorm_core::mapping::gamepad::models::DeviceDefinition;
use padnorm_core::mapping::gamepad::models::InputCapabilities;
use padnorm_core::plugins::Registry;
use padnorm_message::Text;

use super::super as mapping;
use crate::ui::pages::catalog;
use crate::ui::pages::catalog::Catalog;

#[derive(Clone)]
pub(in crate::ui) struct Workspace {
    output: Output,
    pub(in crate::ui::pages::mapping) selected: Option<&'static str>,
    pub(in crate::ui::pages::mapping) previous: Option<&'static str>,
    pub(in crate::ui::pages::mapping) pages: BTreeMap<&'static str, mapping::Page>,
    capabilities: Option<InputCapabilities>,
}

#[derive(Debug, Clone)]
pub(in crate::ui) enum Message {
    ButtonMapping(&'static str, mapping::Message),
    Catalog(catalog::Message),
    Save(&'static str),
    Saved(Result<Box<Snapshot>, Text>),
}

impl Workspace {
    pub(in crate::ui) fn new(output: Output) -> Self {
        Self {
            output,
            selected: None,
            previous: None,
            pages: BTreeMap::new(),
            capabilities: None,
        }
    }

    /// 选中型号时用目录中的基线建立草稿，尚未加载时等待同步消息。
    pub(in crate::ui) fn select(
        &mut self,
        device: Option<&'static DeviceDefinition>,
        capabilities: Option<InputCapabilities>,
        catalog: &Catalog,
    ) {
        let selected = device.map(|device| device.id);
        // 快速连切时，尚未出图的中间设备不能取代最后可见的设备。
        if self.selected != selected {
            self.end_edit();
            self.previous = self
                .selected
                .filter(|id| {
                    self.pages
                        .get(id)
                        .is_some_and(|page| page.diagram.has_frame())
                })
                .or(self.previous)
                .filter(|id| selected.is_some_and(|next| next != *id));
            self.selected = selected;
            // 草稿按型号保留，手柄图只留当前和上一个已出图的型号。
            for (&id, page) in &mut self.pages {
                if Some(id) != selected {
                    page.diagram.deactivate(Some(id) == self.previous);
                }
            }
        }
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
            .or_insert_with(|| mapping::Page::new(baseline, self.output.clone()));
        if self.selected == Some(device) {
            page.set_capabilities(self.capabilities);
        }
    }

    /// 基线变化时由对应草稿页判断是否保留本地修改并报告冲突。
    fn sync_baseline(&mut self, device: &str, old: &Snapshot, new: &Snapshot) {
        if let Some(page) = self.pages.get_mut(device) {
            page.sync_baseline(old, new);
        }
    }

    fn save(&self, device: &'static str, catalog: &mut Catalog) -> Task<Message> {
        let Some(page) = self.pages.get(device).filter(|page| page.dirty()) else {
            return Task::none();
        };
        let saved = page.saved.clone();
        let draft = page.draft.clone();
        catalog.operation(
            catalog::OperationKind::Edit,
            Some(device),
            move |directory| saved.save(&directory, &draft).map(Box::new),
            Message::Saved,
        )
    }

    pub(in crate::ui) fn end_edit(&mut self) {
        if let Some(page) = self.selected.and_then(|id| self.pages.get_mut(id)) {
            page.history.end_edit();
        }
    }

    pub(in crate::ui) fn selected_dirty(&self) -> bool {
        self.selected.is_some_and(|id| self.dirty(id))
    }

    pub(in crate::ui) fn dirty(&self, device: &str) -> bool {
        self.pages.get(device).is_some_and(mapping::Page::dirty)
    }

    fn apply_catalog(&mut self, catalog: &mut Catalog, message: catalog::Message) -> Task<Message> {
        let selected = catalog.selected();
        catalog
            .apply(message, self.selected_dirty(), |old, baseline| {
                let device = baseline.device.id;
                if selected == Some(device) {
                    self.ensure_page(baseline);
                }
                if let Some(old) = old {
                    self.sync_baseline(device, old, baseline);
                }
            })
            .map(Message::Catalog)
    }

    pub(in crate::ui) fn update(
        &mut self,
        message: Message,
        catalog: &mut Catalog,
        registry: &Registry,
    ) -> Task<Message> {
        let (device, message) = match message {
            Message::Catalog(event) => return self.apply_catalog(catalog, event),
            Message::Save(device) => return self.save(device, catalog),
            Message::Saved(result) => {
                // 只接纳本次保存的型号。先同步对应草稿，再在同一轮更新目录基线并释放写入槽位。
                if let Ok(saved) = &result
                    && let Some(page) = self.pages.get_mut(saved.device.id)
                {
                    page.replace_draft((**saved).clone());
                }
                return self.apply_catalog(catalog, catalog::Message::Written(result));
            }
            Message::ButtonMapping(device, message) => (device, message),
        };
        if matches!(message, mapping::Message::DiagramRequested(_)) && self.selected != Some(device)
        {
            return Task::none();
        }
        if catalog.mapping_busy()
            && !matches!(
                message,
                mapping::Message::DiagramRequested(_) | mapping::Message::DiagramReady(_)
            )
        {
            return Task::none();
        }
        let Some(baseline) = catalog.snapshot(device) else {
            return Task::none();
        };
        let Some(page) = self.pages.get_mut(device) else {
            return Task::none();
        };
        let ready = matches!(message, mapping::Message::DiagramReady(_));
        let task = page.update(message, baseline, registry);
        // 两个型号共用两份缓存，不能给每个型号再各留一套旧配色。
        if ready && self.previous.is_some() {
            page.diagram.retain_frame();
        }
        task.map(move |message| Message::ButtonMapping(device, message))
    }
}

#[cfg(test)]
#[path = "../../../../../tests/src/ui/pages/mapping/state/workspace_test.rs"]
mod tests;
