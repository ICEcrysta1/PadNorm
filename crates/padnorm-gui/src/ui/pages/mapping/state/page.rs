//! 映射草稿、配置基线与编辑操作。

use std::collections::BTreeSet;

use iced_controls::runtime::Task;
use padnorm_core::files::catalog::Snapshot;
use padnorm_core::integrations::output::Category;
use padnorm_core::integrations::output::Output;
use padnorm_core::mapping::ButtonBinding;
use padnorm_core::mapping::SystemButton;
use padnorm_core::mapping::TouchpadSide;
use padnorm_core::mapping::gamepad::AxisConfig;
use padnorm_core::mapping::gamepad::PressSource;
use padnorm_core::mapping::gamepad::models::DeviceDefinition;
use padnorm_core::mapping::gamepad::models::InputCapabilities;
use padnorm_core::plugins::Registry;
use padnorm_core::settings::profile::Layer;
use padnorm_core::settings::profile::PluginSlot;
use padnorm_core::settings::profile::Profile;
use padnorm_message::message;
use padnorm_plugin_api::ConfigValue;

use super::super::view::diagram;
use super::BindingEdit;
use super::CurveEdit;
use super::Message;
use super::Selection;
use crate::ui::workspace::History;

#[derive(Clone)]
pub(in crate::ui) struct Page {
    output: Output,
    pub(in crate::ui::pages::mapping) device: &'static DeviceDefinition,
    pub(in crate::ui::pages::mapping) capabilities: InputCapabilities,
    /// 三方合并的编辑基线。目录同步时保留未保存草稿的起点。
    pub(super) saved: Snapshot,
    pub(in crate::ui::pages::mapping) draft: Profile,
    pub(in crate::ui::pages::mapping) history: History<Profile>,
    differences: [LayerDiff; SystemButton::ALL.len()],
    profile_fields_changed: bool,
    pub(in crate::ui::pages::mapping) layer: usize,
    pub(in crate::ui::pages::mapping) selected: Selection,
    pub(in crate::ui::pages::mapping) diagram: diagram::Diagram,
    /// 外部修改与草稿冲突时允许恢复到当前基线，冲突由原生弹窗通知。
    pub(in crate::ui::pages::mapping) conflict: bool,
}

#[derive(Clone, Default)]
struct LayerDiff {
    dirty: bool,
    selections: BTreeSet<Selection>,
}

impl LayerDiff {
    fn between(draft: &Layer, current: &Layer) -> Self {
        if draft == current {
            return Self::default();
        }
        let plugins_changed = draft.plugin_config() != current.plugin_config();
        let changed = |slot: PluginSlot| {
            if plugins_changed {
                let key = slot.key();
                if draft.plugin_config().get(&key) != current.plugin_config().get(&key) {
                    return true;
                }
            }
            match slot {
                PluginSlot::Button(source) => draft.binding(source) != current.binding(source),
                PluginSlot::Axis(axis) => draft.axis(axis) != current.axis(axis),
            }
        };
        Self {
            dirty: true,
            selections: Selection::all()
                .filter(|selection| selection.slots().any(changed))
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
            history: History::default(),
            differences: Default::default(),
            profile_fields_changed: false,
            layer: 0,
            selected: Selection::Button(padnorm_core::mapping::GamepadButton::South),
            diagram: diagram::Diagram::new(device),
            conflict: false,
        }
    }

    pub(super) fn set_capabilities(&mut self, capabilities: InputCapabilities) {
        self.capabilities = capabilities;
        let split = self.draft.touchpad_split;
        if !self.selected.is_available(capabilities, split)
            && let Some(first) = Selection::available(capabilities, split).next()
        {
            self.selected = first;
        }
    }

    pub(in crate::ui) fn dirty(&self) -> bool {
        self.profile_fields_changed || self.differences.iter().any(|layer| layer.dirty)
    }

    pub(super) fn replace_draft(&mut self, baseline: Snapshot) {
        self.history.clear();
        self.draft = baseline.profile.clone();
        self.refresh_touchpad_selection();
        self.saved = baseline;
        self.differences = Default::default();
        self.profile_fields_changed = false;
        self.conflict = false;
    }

    fn refresh_touchpad_selection(&mut self) {
        let split = self.draft.touchpad_split;
        if let Selection::Touchpad(region) = self.selected
            && !region.is_active(split)
        {
            let side = if split[region.pad] {
                TouchpadSide::Left
            } else {
                TouchpadSide::Whole
            };
            self.selected = Selection::Touchpad(region.pad.region(side));
        }
    }

    fn refresh_layer_diff(&mut self, baseline: &Snapshot) {
        let layer = self.layer;
        self.differences[layer] =
            LayerDiff::between(&self.draft.layers[layer], &baseline.profile.layers[layer]);
    }

    /// 基线刷新：按草稿原始基线 saved 判脏（而非 Catalog 旧快照，避免连续外部修改
    /// 恰好等于草稿时误判未脏）。未脏则跟随新基线；脏草稿保留，仅当本次同步改变路径或
    /// 内容才报外部修改冲突（仅目录索引变化不报），草稿始终不被覆盖。
    pub(in crate::ui) fn sync_baseline(&mut self, old: &Snapshot, new: &Snapshot) {
        if self.draft == self.saved.profile {
            self.replace_draft(new.clone());
            return;
        }
        let mut profile_changed = fields_differ(&old.profile, &new.profile);
        self.profile_fields_changed = fields_differ(&self.draft, &new.profile);
        for (index, (old_layer, new_layer)) in old
            .profile
            .layers
            .iter()
            .zip(&new.profile.layers)
            .enumerate()
        {
            if old_layer != new_layer {
                profile_changed = true;
                self.differences[index] = LayerDiff::between(&self.draft.layers[index], new_layer);
            }
        }
        if new.path != old.path || profile_changed {
            self.history.clear();
            // 保留草稿原始基线（saved 不动），保存时以此为 base 三方合并外部修改。
            // 冲突只通知一次，避免每次基线刷新重复弹窗。
            if !self.conflict {
                self.output
                    .warning(Category::Mapping, message::profile_external_change());
            }
            self.conflict = true;
        }
    }

    pub(in crate::ui) fn update(
        &mut self,
        message: Message,
        baseline: &Snapshot,
        registry: &Registry,
    ) -> Task<Message> {
        let matched_external = self.conflict && !self.dirty() && self.saved.path == baseline.path;
        match message {
            Message::DiagramRequested(request) => return self.diagram.request(*request),
            Message::DiagramReady(result) => return self.diagram.ready(result, &self.output),
            Message::Select(selected) => {
                if selected.is_available(self.capabilities, self.draft.touchpad_split) {
                    self.history.end_edit();
                    self.selected = selected;
                }
            }
            Message::Layer(layer) => {
                if layer < self.draft.layers.len() {
                    self.history.end_edit();
                    self.layer = layer;
                }
            }
            Message::Discard => self.replace_draft(baseline.clone()),
            Message::Undo | Message::Redo => {
                let restored = if matches!(message, Message::Undo) {
                    self.history.undo(&mut self.draft)
                } else {
                    self.history.redo(&mut self.draft)
                };
                if restored {
                    self.refresh_touchpad_selection();
                    self.profile_fields_changed = fields_differ(&self.draft, &baseline.profile);
                    // 历史由所有层共用，撤销的编辑可能来自当前层以外。
                    self.differences = std::array::from_fn(|index| {
                        LayerDiff::between(
                            &self.draft.layers[index],
                            &baseline.profile.layers[index],
                        )
                    });
                }
            }
            edit => {
                let continuous = matches!(
                    edit,
                    Message::StickNumber(..)
                        | Message::TriggerNumber(..)
                        | Message::Binding(_, BindingEdit::Number(..))
                        | Message::Curve(
                            CurveEdit::Strength(_)
                                | CurveEdit::PointCount(_)
                                | CurveEdit::Point { .. }
                        )
                        | Message::PluginConfig(_, _, _, _, ConfigValue::Slider(_))
                );
                let before = self.draft.clone();
                self.edit(edit, registry, &before.layers[self.layer]);
                self.history
                    .record(before, &self.draft, continuous.then_some(()));
                self.refresh_layer_diff(baseline);
                self.profile_fields_changed = fields_differ(&self.draft, &baseline.profile);
            }
        }
        // 草稿与外部版本一致后，下一次实际编辑从该版本开始，改回旧值也算修改。
        if matched_external && self.dirty() {
            self.saved.clone_from(baseline);
            self.conflict = false;
        }
        Task::none()
    }

    fn edit(&mut self, message: Message, registry: &Registry, before: &Layer) {
        let output = self.draft.output_kind(self.device);
        let available = |source| {
            self.capabilities.supports(source)
                && match source {
                    PressSource::Button(_) => true,
                    PressSource::Touchpad(region, _) => region.is_active(self.draft.touchpad_split),
                }
        };
        let layer = &mut self.draft.layers[self.layer];
        let slot = match message {
            Message::OutputModel(output) => {
                self.draft.output = output;
                return;
            }
            Message::TouchpadSplit(id, split) => {
                if self.capabilities.touchpad(id).fingers > 0 {
                    self.draft.touchpad_split[id] = split;
                    self.refresh_touchpad_selection();
                }
                return;
            }
            Message::ResetSelected => {
                for slot in self.selected.supported_slots(self.capabilities) {
                    layer.plugin_config_mut().remove(&slot.key());
                    match slot {
                        PluginSlot::Axis(axis) => {
                            *layer.edit_axis(axis) = AxisConfig::for_axis(axis)
                        }
                        PluginSlot::Button(PressSource::Button(button)) => {
                            if let Some(binding) = layer.binding_mut(button) {
                                *binding = ButtonBinding::identity(button);
                            }
                        }
                        PluginSlot::Button(PressSource::Touchpad(region, action)) => {
                            layer.set_touchpad_binding(region, action, None);
                        }
                    }
                }
                return;
            }
            Message::PluginConfig(index, slot, target, id, value) => {
                if index == self.layer
                    && self
                        .selected
                        .supported_slots(self.capabilities)
                        .any(|item| item == slot)
                {
                    layer.set_plugin_value(slot, target, id, value, registry);
                }
                return;
            }
            Message::Binding(source, edit) => {
                if !available(source) {
                    return;
                }
                let Some(binding) = layer.binding_mut(source) else {
                    return;
                };
                edit.apply(binding, output, self.layer);
                PluginSlot::Button(source)
            }
            Message::TouchpadEnabled(region, action, enabled) => {
                let source = PressSource::Touchpad(region, action);
                if !available(source) || enabled == layer.binding(source).is_some() {
                    return;
                }
                layer.set_touchpad_binding(
                    region,
                    action,
                    enabled.then(|| ButtonBinding::identity(output.default_button(source))),
                );
                PluginSlot::Button(source)
            }
            _ => {
                let Some(axis) = self
                    .selected
                    .axis()
                    .filter(|axis| self.capabilities.has_axis(*axis))
                else {
                    return;
                };
                match layer.edit_axis(axis) {
                    AxisConfig::Stick(stick) => match message {
                        Message::Curve(edit) => {
                            edit.apply(&mut stick.curve, &mut stick.curve_parameters)
                        }
                        Message::StickNumber(parameter, value) => parameter.edit(stick, value),
                        Message::InvertY(value) => stick.invert_y = value,
                        Message::Circular(value) => stick.circular = value,
                        Message::StickPlugin(value) => stick.plugin = value,
                        _ => return,
                    },
                    AxisConfig::Trigger(trigger) => match message {
                        Message::Curve(edit) => {
                            edit.apply(&mut trigger.curve, &mut trigger.curve_parameters)
                        }
                        Message::TriggerNumber(parameter, value) => parameter.edit(trigger, value),
                        Message::TriggerOutput(value) => trigger.output_mode = value,
                        Message::TriggerPlugin(value) => trigger.plugin = value,
                        Message::QuickTrigger(value) => trigger.quick_trigger = value,
                        _ => return,
                    },
                }
                PluginSlot::Axis(axis)
            }
        };
        // 扳机轴与按压、触摸与按压分别保存配置，只清理实际切换了插件的槽位。
        let target = layer.plugin_target(slot);
        if before.plugin_target(slot) != target {
            let key = slot.key();
            if let Some(entry) = layer.plugin_config().get(&key)
                && Some(&entry.target) != target
            {
                layer.plugin_config_mut().remove(&key);
            }
        }
    }

    pub(in crate::ui::pages::mapping) fn layer_changes(&self) -> &BTreeSet<Selection> {
        &self.differences[self.layer].selections
    }
}

fn fields_differ(a: &Profile, b: &Profile) -> bool {
    a.output != b.output || a.touchpad_split != b.touchpad_split
}

#[cfg(test)]
#[path = "../../../../../tests/src/ui/pages/mapping/state/page_test.rs"]
mod tests;
