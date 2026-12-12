//! 映射草稿、配置基线与编辑操作。

use std::collections::BTreeSet;

use iced_controls::runtime::Task;
use padnorm_core::files::catalog::Snapshot;
use padnorm_core::integrations::output::Category;
use padnorm_core::integrations::output::Output;
use padnorm_core::mapping::ButtonBinding;
use padnorm_core::mapping::SystemButton;
use padnorm_core::mapping::TouchpadAction;
use padnorm_core::mapping::TouchpadSide;
use padnorm_core::mapping::gamepad::AxisConfig;
use padnorm_core::mapping::gamepad::PressSource;
use padnorm_core::mapping::gamepad::models::DeviceDefinition;
use padnorm_core::mapping::gamepad::models::InputCapabilities;
use padnorm_core::plugins::Registry;
use padnorm_core::settings::profile::Layer;
use padnorm_core::settings::profile::Profile;
use padnorm_message::message;

use super::super::view::diagram;
use super::BindingEdit;
use super::Message;
use super::Selection;
use crate::ui::pages::catalog::Catalog;

#[derive(Clone)]
pub(in crate::ui) struct Page {
    output: Output,
    pub(in crate::ui::pages::mapping) device: &'static DeviceDefinition,
    pub(in crate::ui::pages::mapping) capabilities: InputCapabilities,
    /// 草稿对应的原始基线，保存时据此做冲突检查；外部修改刷新 Catalog 当前基线
    /// 不影响它，脏草稿因此仍能拒绝覆盖外部修改（与 Catalog 的当前基线职责不同）。
    pub(super) saved: Snapshot,
    pub(in crate::ui::pages::mapping) draft: Profile,
    differences: [LayerDiff; SystemButton::ALL.len()],
    profile_fields_changed: bool,
    pub(in crate::ui::pages::mapping) layer: usize,
    pub(in crate::ui::pages::mapping) selected: Selection,
    pub(in crate::ui::pages::mapping) diagram: diagram::Diagram,
    /// 外部修改与脏草稿冲突的工作流标志：驱动"撤销并重新加载"可用；冲突本身经
    /// messages 原生弹窗通知，不再内联报错。
    pub(in crate::ui::pages::mapping) conflict: bool,
}

#[derive(Clone, Default)]
struct LayerDiff {
    dirty: bool,
    selections: BTreeSet<Selection>,
}

impl LayerDiff {
    fn between(device: &DeviceDefinition, draft: &Layer, current: &Layer) -> Self {
        if draft == current {
            return Self::default();
        }
        Self {
            dirty: true,
            selections: Selection::for_device(device)
                .filter(|&selection| changed(selection, draft, current))
                .collect(),
        }
    }
}

impl Page {
    pub(in crate::ui) fn new(baseline: &Snapshot, output: Output) -> Self {
        let device = baseline.device;
        Self {
            output,
            device,
            capabilities: device.input_capabilities(),
            saved: baseline.clone(),
            draft: baseline.profile.clone(),
            differences: Default::default(),
            profile_fields_changed: false,
            layer: 0,
            selected: Selection::Button(padnorm_core::mapping::GamepadButton::South),
            diagram: diagram::Diagram::new(device),
            conflict: false,
        }
    }

    pub(super) fn set_capabilities(&mut self, capabilities: Option<InputCapabilities>) {
        self.capabilities = capabilities.unwrap_or_else(|| self.device.input_capabilities());
        if !self.selected.is_supported(self.capabilities)
            && let Some(selection) = self
                .capabilities
                .buttons()
                .filter_map(|button| {
                    self.draft.layers[self.layer]
                        .binding(button)
                        .map(|_| Selection::Button(button))
                })
                .chain([Selection::LeftStick, Selection::RightStick])
                .find(|selection| selection.is_supported(self.capabilities))
        {
            self.selected = selection;
        }
    }

    pub(in crate::ui) fn dirty(&self) -> bool {
        self.profile_fields_changed || self.differences.iter().any(|layer| layer.dirty)
    }

    pub(in crate::ui::pages::mapping) fn has_touchpad(&self) -> bool {
        self.device.has_touchpad()
            && self.capabilities.supports(PressSource::Touchpad(
                TouchpadSide::Whole,
                TouchpadAction::Touch,
            ))
    }

    fn replace_draft(&mut self, baseline: Snapshot) {
        self.draft = baseline.profile.clone();
        self.refresh_touchpad_selection();
        self.saved = baseline;
        self.differences = Default::default();
        self.profile_fields_changed = false;
        self.conflict = false;
    }

    fn refresh_touchpad_selection(&mut self) {
        let split = self.draft.touchpad_split();
        if !self.selected.is_active(split) {
            self.selected = Selection::Touchpad(if split {
                TouchpadSide::Left
            } else {
                TouchpadSide::Whole
            });
        }
    }

    fn refresh_profile_diff(&mut self, baseline: &Snapshot) {
        self.profile_fields_changed = self.draft.device_id() != baseline.profile.device_id()
            || self.draft.output != baseline.profile.output
            || self.draft.touchpad_split != baseline.profile.touchpad_split;
    }

    fn refresh_layer_diff(&mut self, baseline: &Snapshot) {
        let layer = self.layer;
        self.differences[layer] = LayerDiff::between(
            self.device,
            &self.draft.layers[layer],
            &baseline.profile.layers[layer],
        );
    }

    /// 基线刷新：按草稿原始基线 saved 判脏（而非 Catalog 旧快照，避免连续外部修改
    /// 恰好等于草稿时误判未脏）。未脏则跟随新基线；脏草稿保留，仅当本次同步改变路径或
    /// 内容才报外部修改冲突（仅目录索引变化不报），草稿始终不被覆盖。
    pub(in crate::ui) fn sync_baseline(&mut self, old: &Snapshot, new: &Snapshot) {
        if self.draft == self.saved.profile {
            self.replace_draft(new.clone());
            return;
        }
        let mut profile_changed = old.profile.device_id() != new.profile.device_id()
            || old.profile.output != new.profile.output
            || old.profile.touchpad_split != new.profile.touchpad_split;
        self.refresh_profile_diff(new);
        for (index, (old_layer, new_layer)) in old
            .profile
            .layers
            .iter()
            .zip(&new.profile.layers)
            .enumerate()
        {
            if old_layer != new_layer {
                profile_changed = true;
                self.differences[index] =
                    LayerDiff::between(self.device, &self.draft.layers[index], new_layer);
            }
        }
        if new.path != old.path || profile_changed {
            // 保留草稿原始基线（saved 不动），保存时以此为 base 三方合并外部修改。
            // 冲突只通知一次，避免每次基线刷新重复弹窗。
            if !self.conflict {
                self.output
                    .warning(Category::Mapping, message::profile_external_change());
            }
            self.conflict = true;
        }
    }

    pub(super) fn save(&self, catalog: &mut Catalog) -> Task<Message> {
        if !self.dirty() {
            return Task::none();
        }
        let saved = self.saved.clone();
        let draft = self.draft.clone();
        catalog.operation(
            crate::ui::pages::catalog::OperationKind::Edit,
            Some(self.device.id),
            move |directory| saved.save(&directory, &draft).map(Box::new),
            Message::Saved,
        )
    }

    pub(in crate::ui) fn update(
        &mut self,
        message: Message,
        baseline: &Snapshot,
        registry: &Registry,
    ) -> Task<Message> {
        match message {
            Message::DiagramRequested(request) => return self.diagram.request(*request),
            Message::DiagramReady(result) => return self.diagram.ready(result, &self.output),
            Message::Saved(result) => {
                if let Ok(saved) = result {
                    self.replace_draft(*saved);
                }
            }
            Message::Select(selected) => {
                if selected.is_supported(self.capabilities)
                    && selected.is_active(self.draft.touchpad_split())
                    && !matches!(selected, Selection::Button(button) if self.draft.layers[self.layer].binding(button).is_none())
                {
                    self.selected = selected;
                }
            }
            Message::Layer(layer) if layer < self.draft.layers.len() => self.layer = layer,
            Message::Layer(_) => {}
            Message::OutputModel(output) => {
                self.draft.output = output;
                self.refresh_profile_diff(baseline);
            }
            Message::TouchpadSplit(split) => {
                if self.has_touchpad() {
                    self.draft.touchpad_split = Some(split);
                    self.refresh_touchpad_selection();
                    self.refresh_profile_diff(baseline);
                }
            }
            Message::Save => {}
            // 放弃草稿直接回到内存基线，零读盘；基线由 Catalog 监视保持新鲜。
            Message::Discard => {
                self.replace_draft(baseline.clone());
            }
            Message::ResetSelected => {
                for slot in self.selected.plugin_slots().into_iter().flatten() {
                    self.draft.layers[self.layer]
                        .plugin_config_mut()
                        .remove(&slot.key());
                }
                if let Some(axis) = self.selected.axis() {
                    *self.draft.layers[self.layer].edit_axis(axis) = AxisConfig::for_axis(axis);
                }
                match self.selected {
                    Selection::Button(button) => {
                        #[expect(
                            clippy::expect_used,
                            reason = "当前选中的按钮绑定已随设备草稿加载"
                        )]
                        let binding = self.draft.layers[self.layer]
                            .binding_mut(button)
                            .expect("映射草稿包含当前选中的按钮绑定");
                        *binding = ButtonBinding::identity(button);
                    }
                    Selection::LeftStick | Selection::RightStick => {}
                    Selection::Touchpad(side) => {
                        #[expect(clippy::expect_used, reason = "只有带触摸板的设备可选触摸板分区")]
                        let touchpad = self.draft.layers[self.layer]
                            .touchpad_mut()
                            .expect("映射草稿包含当前选中的触摸板");
                        *touchpad.region_mut(side) = Default::default();
                    }
                }
                self.refresh_layer_diff(baseline);
            }
            edit => {
                self.edit(edit, registry);
                self.refresh_layer_diff(baseline);
            }
        }
        Task::none()
    }

    fn edit(&mut self, message: Message, registry: &Registry) {
        let target_changed = matches!(
            &message,
            Message::Binding(_, BindingEdit::Target(_))
                | Message::TouchpadEnabled(..)
                | Message::StickPlugin(_)
                | Message::TriggerPlugin(_)
        );
        match message {
            Message::PluginConfig(layer, slot, target, id, value) => {
                if layer == self.layer && self.selected.plugin_slots().contains(&Some(slot)) {
                    self.draft.layers[layer].set_plugin_value(slot, target, id, value, registry);
                }
                return;
            }
            Message::Binding(source, ref edit) => {
                let output = self.draft.output_kind(self.device);
                if self.capabilities.supports(source)
                    && !matches!(source, PressSource::Touchpad(side, _) if !side.is_active(self.draft.touchpad_split()))
                    && let Some(binding) = self.draft.layers[self.layer].binding_mut(source)
                {
                    edit.clone().apply(binding, output, self.layer);
                }
            }
            Message::TouchpadEnabled(side, action, enabled) => {
                let split = self.draft.touchpad_split();
                let output = self.draft.output_kind(self.device);
                let layer = &mut self.draft.layers[self.layer];
                let source = PressSource::Touchpad(side, action);
                if side.is_active(split)
                    && self.capabilities.supports(source)
                    && enabled != layer.binding(source).is_some()
                {
                    layer.set_touchpad_binding(
                        side,
                        action,
                        enabled.then(|| ButtonBinding::identity(output.default_button(source))),
                    );
                }
            }
            _ => {}
        }
        if let Some(axis) = self
            .selected
            .axis()
            .filter(|axis| self.capabilities.has_axis(*axis))
        {
            match self.draft.layers[self.layer].edit_axis(axis) {
                AxisConfig::Stick(stick) => match message {
                    Message::Curve(edit) => {
                        edit.apply(&mut stick.curve, &mut stick.curve_parameters)
                    }
                    Message::StickNumber(parameter, value) => parameter.edit(stick, value),
                    Message::InvertY(value) => stick.invert_y = value,
                    Message::Circular(value) => stick.circular = value,
                    Message::StickPlugin(value) => stick.plugin = value,
                    _ => {}
                },
                AxisConfig::Trigger(trigger) => match message {
                    Message::Curve(edit) => {
                        edit.apply(&mut trigger.curve, &mut trigger.curve_parameters)
                    }
                    Message::TriggerNumber(parameter, value) => parameter.edit(trigger, value),
                    Message::TriggerOutput(value) => trigger.output_mode = value,
                    Message::TriggerPlugin(value) => trigger.plugin = value,
                    Message::DefaultActuation(value) => {
                        trigger.actuation = (!value).then_some(15.0)
                    }
                    Message::QuickTrigger(value) => trigger.quick_trigger = value,
                    _ => {}
                },
            }
        }
        if target_changed {
            let layer = &mut self.draft.layers[self.layer];
            for slot in self.selected.plugin_slots().into_iter().flatten() {
                let key = slot.key();
                if let Some(entry) = layer.plugin_config().get(&key)
                    && layer.plugin_target(slot) != Some(&entry.target)
                {
                    layer.plugin_config_mut().remove(&key);
                }
            }
        }
    }

    pub(in crate::ui::pages::mapping) fn layer_changes(&self) -> &BTreeSet<Selection> {
        &self.differences[self.layer].selections
    }
}

fn changed(selection: Selection, profile: &Layer, saved: &Layer) -> bool {
    if selection.plugin_slots().into_iter().flatten().any(|slot| {
        let key = slot.key();
        profile.plugin_config().get(&key) != saved.plugin_config().get(&key)
    }) {
        return true;
    }
    if selection
        .axis()
        .is_some_and(|axis| profile.axis(axis) != saved.axis(axis))
    {
        return true;
    }
    match selection {
        Selection::Touchpad(side) => {
            profile.touchpad().map(|touchpad| touchpad.region(side))
                != saved.touchpad().map(|touchpad| touchpad.region(side))
        }
        Selection::Button(button) => profile.binding(button) != saved.binding(button),
        Selection::LeftStick | Selection::RightStick => false,
    }
}

#[cfg(test)]
#[path = "../../../../../tests/src/ui/pages/mapping/state/page_test.rs"]
mod tests;
