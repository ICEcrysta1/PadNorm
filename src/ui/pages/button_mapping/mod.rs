//! 按钮映射工作区：只维护草稿与映射交互，基线由共享 Catalog 经 main_page 传入。

use crate::i18n::message;
mod diagram;
mod layout;
mod properties;
pub(in crate::ui) mod selection;
pub(in crate::ui) mod workspace;

use std::collections::BTreeSet;

use iced::Border;
use iced::Element;
use iced::Fill;
use iced::Font;
use iced::Pixels;
use iced::Task;
use iced::font;
use iced::widget::column;
use iced::widget::container;
use iced::widget::responsive;
use iced::widget::row;
use iced::widget::text;

use crate::assets::action;
use crate::mapping::ButtonBinding;
use crate::mapping::Curve;
use crate::mapping::NumberParameter;
use crate::mapping::StickConfig;
use crate::mapping::Target;
use crate::mapping::TouchpadAction;
use crate::mapping::TouchpadSide;
use crate::mapping::TriggerConfig;
use crate::mapping::TriggerOutput;
use crate::mapping::gamepad::AxisConfig;
use crate::mapping::gamepad::PressSource;
use crate::mapping::gamepad::controls::axes::CURVE_STRENGTH;
use crate::mapping::gamepad::controls::axes::CurveParameters;
use crate::mapping::gamepad::device::models::DeviceDefinition;
use crate::mapping::gamepad::device::models::InputCapabilities;
use crate::plugins::Registry;
use crate::settings::catalog::Snapshot;
use crate::settings::profile::Layer;
use crate::settings::profile::PluginSlot;
use crate::settings::profile::Profile;
use crate::ui::catalog::Catalog;
use crate::ui::catalog::check_icon;
use crate::ui::catalog::profile_icon;
use crate::ui::catalog::profile_name;
use crate::ui::controls;
use crate::ui::theme::Palette;
use crate::ui::theme::{self};
use controls::caption;
use controls::label;
use padnorm_plugin_api::ConfigValue;
use padnorm_plugin_api::ControlId;
use selection::Selection;

#[derive(Clone)]
pub(in crate::ui) struct Page {
    device: &'static DeviceDefinition,
    capabilities: InputCapabilities,
    /// 草稿对应的原始基线，保存时据此做冲突检查；外部修改刷新 Catalog 当前基线
    /// 不影响它，脏草稿因此仍能拒绝覆盖外部修改（与 Catalog 的当前基线职责不同）。
    saved: Snapshot,
    draft: Profile,
    differences: [LayerDiff; 4],
    device_changed: bool,
    layer: usize,
    selected: Selection,
    diagram: diagram::Diagram,
    /// 外部修改与脏草稿冲突的工作流标志：驱动"撤销并重新加载"可用；冲突本身经
    /// messages 原生弹窗通知，不再内联报错。
    conflict: bool,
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

#[derive(Debug, Clone)]
pub(in crate::ui) enum Message {
    DiagramRequested(Box<diagram::Request>),
    DiagramReady(Result<std::sync::Arc<diagram::Prepared>, String>),
    Select(Selection),
    Layer(usize),
    Binding(PressSource, BindingEdit),
    TouchpadEnabled(TouchpadSide, TouchpadAction, bool),
    Curve(CurveEdit),
    StickNumber(NumberParameter<StickConfig>, f32),
    TriggerNumber(NumberParameter<TriggerConfig>, f32),
    InvertY(bool),
    Circular(bool),
    StickPlugin(Option<crate::plugins::StickTarget>),
    TriggerPlugin(Option<crate::plugins::TriggerTarget>),
    PluginConfig(usize, PluginSlot, ControlId, String, ConfigValue),
    TriggerOutput(TriggerOutput),
    DefaultActuation(bool),
    QuickTrigger(bool),
    ResetSelected,
    Discard,
    Save,
    /// 保存完成结果；配置操作的 Written/Exported/Imported 已迁去 Catalog。
    Saved(Result<Box<Snapshot>, String>),
}

#[derive(Debug, Clone, Copy)]
pub(in crate::ui) enum CurveEdit {
    Kind(Curve),
    Strength(f32),
    PointCount(f32),
    Point {
        id: usize,
        coordinates: [Option<f64>; 2],
        step: f64,
    },
    RemovePoint(usize),
}

impl CurveEdit {
    fn apply(self, kind: &mut Curve, parameters: &mut CurveParameters) {
        match self {
            Self::Kind(value) => *kind = value,
            Self::Strength(value) => {
                parameters.strength = ((f64::from(value) * 100.0).round() / 100.0)
                    .clamp(*CURVE_STRENGTH.start(), *CURVE_STRENGTH.end());
            }
            Self::PointCount(value) => parameters.set_point_count(value.round() as usize),
            Self::Point {
                id,
                coordinates,
                step,
            } => parameters.set_point(id, coordinates, step),
            Self::RemovePoint(id) => {
                if parameters.remove_point(id) {
                    *kind = Curve::Linear;
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
pub(in crate::ui) enum BindingEdit {
    Target(Target),
    Turbo(bool),
    PassThroughShift(bool),
    Number(NumberParameter<ButtonBinding>, f32),
    Toggle(bool),
}

impl BindingEdit {
    fn apply(self, binding: &mut ButtonBinding, device: &DeviceDefinition, layer: usize) {
        match self {
            Self::Target(target)
                if target.is_supported_by(device)
                    && !matches!(target, Target::System { system } if system.layer() == layer) =>
            {
                binding.target = target;
                if !matches!(binding.target, Target::System { .. }) {
                    binding.pass_through_shift = false;
                }
                if matches!(binding.target, Target::System { .. }) {
                    binding.turbo = false;
                }
            }
            Self::Turbo(value) if !matches!(binding.target, Target::System { .. }) => {
                binding.turbo = value
            }
            Self::PassThroughShift(value) if matches!(binding.target, Target::System { .. }) => {
                binding.pass_through_shift = value
            }
            Self::Number(parameter, value) => parameter.edit(binding, value),
            Self::Toggle(value) => binding.toggle = value,
            _ => {}
        }
    }
}

impl Page {
    pub(in crate::ui) fn new(baseline: &Snapshot) -> Self {
        let device = baseline.device;
        Self {
            device,
            capabilities: device.input_capabilities(),
            saved: baseline.clone(),
            draft: baseline.profile.clone(),
            differences: Default::default(),
            device_changed: false,
            layer: 0,
            selected: Selection::Button(crate::mapping::GamepadButton::South),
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
        self.device_changed || self.differences.iter().any(|layer| layer.dirty)
    }

    fn replace_draft(&mut self, baseline: Snapshot) {
        self.draft = baseline.profile.clone();
        self.saved = baseline;
        self.differences = Default::default();
        self.device_changed = false;
        self.conflict = false;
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
        let mut profile_changed = old.profile.device != new.profile.device;
        self.device_changed = self.draft.device != new.profile.device;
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
            // 冲突经 messages 通知一次，避免每次基线刷新重复弹窗。
            if !self.conflict {
                crate::messages::warning(
                    crate::messages::Category::Mapping,
                    message::profile_external_change(),
                );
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
            crate::ui::catalog::OperationKind::Edit,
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
            Message::DiagramReady(result) => return self.diagram.ready(result),
            Message::Saved(result) => {
                if let Ok(saved) = result {
                    self.replace_draft(*saved);
                }
            }
            Message::Select(selected) => {
                if selected.is_supported(self.capabilities)
                    && !matches!(selected, Selection::Button(button) if self.draft.layers[self.layer].binding(button).is_none())
                {
                    self.selected = selected;
                }
            }
            Message::Layer(layer) if layer < self.draft.layers.len() => self.layer = layer,
            Message::Layer(_) => {}
            Message::Save => {}
            // 放弃草稿直接回到内存基线，零读盘；基线由 Catalog 监视保持新鲜。
            Message::Discard => {
                self.replace_draft(baseline.clone());
            }
            Message::ResetSelected => {
                for slot in plugin_slots(self.selected).into_iter().flatten() {
                    self.draft.layers[self.layer]
                        .plugin_config_mut()
                        .remove(&slot.key());
                }
                if let Some(axis) = self.selected.axis() {
                    *self.draft.layers[self.layer].edit_axis(axis) = AxisConfig::for_axis(axis);
                }
                match self.selected {
                    Selection::Button(button) => {
                        *self.draft.layers[self.layer].binding_mut(button).unwrap() =
                            ButtonBinding::identity(button);
                    }
                    Selection::LeftStick | Selection::RightStick => {}
                    Selection::Touchpad(side) => {
                        *self.draft.layers[self.layer]
                            .touchpad_mut()
                            .unwrap()
                            .region_mut(side) = Default::default()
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
                if layer == self.layer && plugin_slots(self.selected).contains(&Some(slot)) {
                    self.draft.layers[layer].set_plugin_value(slot, target, id, value, registry);
                }
                return;
            }
            Message::Binding(source, ref edit) => {
                if self.capabilities.supports(source)
                    && let Some(binding) = self.draft.layers[self.layer].binding_mut(source)
                {
                    edit.clone().apply(binding, self.device, self.layer);
                }
            }
            Message::TouchpadEnabled(side, action, enabled) => {
                let layer = &mut self.draft.layers[self.layer];
                let source = PressSource::Touchpad(side, action);
                if self.capabilities.supports(source) && enabled != layer.binding(source).is_some()
                {
                    layer.set_touchpad_binding(
                        side,
                        action,
                        enabled.then(|| ButtonBinding::identity(source.output_button())),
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
            for slot in plugin_slots(self.selected).into_iter().flatten() {
                let key = slot.key();
                if let Some(entry) = layer.plugin_config().get(&key)
                    && layer.plugin_target(slot) != Some(&entry.target)
                {
                    layer.plugin_config_mut().remove(&key);
                }
            }
        }
    }

    pub(in crate::ui) fn view<'a>(
        &'a self,
        palette: Palette,
        baseline: &'a Snapshot,
        catalog: &Catalog,
        icons: &'a crate::ui::pages::plugin::ButtonIcons,
    ) -> Element<'a, Message> {
        let locked = catalog.mapping_busy();
        let saving_locked = !locked && catalog.busy();
        let dirty = self.dirty();
        let can_discard = dirty || self.conflict;
        let header = responsive(move |size| {
            let breadcrumb = || caption(palette, message::mapping_breadcrumb(&self.device.name));
            let title = || {
                text(message::mapping_title())
                    .font(Font {
                        weight: font::Weight::Semibold,
                        ..theme::FONT
                    })
                    .size(24)
                    .line_height(Pixels(35.0))
                    .color(palette.text_bright)
            };
            let discard = controls::button(
                palette,
                row![
                    undo_icon(palette.text_primary).opacity(if can_discard {
                        1.0_f32
                    } else {
                        0.5_f32
                    }),
                    label(palette, message::ui_reload()).color_maybe(None::<iced::Color>),
                ]
                .spacing(7)
                .align_y(iced::Center),
                controls::ButtonTone::Standard,
            )
            .on_press_maybe(can_discard.then_some(Message::Discard));
            let save = controls::button(
                palette,
                row![
                    check_icon(14, palette.success_foreground).opacity(if dirty {
                        1.0_f32
                    } else {
                        0.5_f32
                    }),
                    label(palette, message::ui_save_apply()).color_maybe(None::<iced::Color>),
                ]
                .spacing(7)
                .align_y(iced::Center),
                controls::ButtonTone::Success,
            )
            .on_press_maybe(dirty.then_some(Message::Save));
            let save = controls::lock_input(saving_locked, save);
            let actions: Element<'_, Message> = if size.width < 300.0 {
                column![discard, save].spacing(8).into()
            } else {
                row![discard, save].spacing(8).into()
            };
            // 窄窗口让操作换行，避免压缩标题或遮挡图形。
            if size.width < 640.0 {
                column![column![breadcrumb(), title()].spacing(5), actions]
                    .spacing(10)
                    .into()
            } else {
                // 操作按钮与大字标题同一行居中对齐，面包屑独立在上方。
                column![
                    breadcrumb(),
                    row![title().width(Fill), actions]
                        .spacing(10)
                        .align_y(iced::alignment::Vertical::Center)
                ]
                .spacing(5)
                .into()
            }
        })
        .height(iced::Shrink);
        let catalog = &baseline.settings.devices[self.device.id];
        let current = row![
            profile_icon(palette, true),
            label(palette, profile_name(&catalog.active)).color(palette.text_bright),
        ]
        .spacing(9)
        .align_y(iced::Center);
        let bar = container(
            row![
                current,
                label(palette, message::mapping_layer()).color(palette.text_bright),
                controls::segmented(
                    palette,
                    &[0, 1, 2, 3],
                    |layer| layer == self.layer,
                    |layer| Some(Message::Layer(layer)),
                    controls::SegmentedAppearance::Inset,
                ),
            ]
            .spacing(12)
            .align_y(iced::Center),
        )
        .padding(12)
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(palette.control.into()),
            border: Border {
                radius: 6.0.into(),
                ..Border::default()
            },
            ..Default::default()
        });
        let mut body = column![header, bar].spacing(20).width(Fill).height(Fill);
        body = body.push(self.diagram.view(
            palette,
            self.selected,
            &self.draft.layers[self.layer],
            &self.differences[self.layer].selections,
            self.capabilities,
            icons,
        ));
        controls::lock_input(
            locked,
            controls::panel(palette, body, palette.background).padding(20),
        )
    }

    pub(in crate::ui) fn properties<'a>(
        &'a self,
        palette: Palette,
        busy: bool,
        registry: &'a Registry,
        icons: &'a crate::ui::pages::plugin::ButtonIcons,
    ) -> Element<'a, Message> {
        if !self.selected.is_supported(self.capabilities) {
            return iced::widget::Space::new().into();
        }
        properties::view(
            palette,
            (self.device, self.capabilities),
            self.selected,
            &self.draft.layers[self.layer],
            self.layer,
            self.differences[self.layer]
                .selections
                .contains(&self.selected),
            busy,
            registry,
            icons,
        )
    }
}

fn undo_icon(color: iced::Color) -> controls::Graphic {
    controls::operation_icon(action::ROTATE_CCW, 14, color)
}

fn changed(selection: Selection, profile: &Layer, saved: &Layer) -> bool {
    if plugin_slots(selection).into_iter().flatten().any(|slot| {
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

fn plugin_slots(selection: Selection) -> [Option<PluginSlot>; 2] {
    match selection {
        Selection::LeftStick | Selection::RightStick => {
            [selection.axis().map(PluginSlot::Axis), None]
        }
        Selection::Button(button) => [
            Some(PluginSlot::Button(button.into())),
            button.trigger_axis().map(PluginSlot::Axis),
        ],
        Selection::Touchpad(side) => [
            Some(PluginSlot::Button(PressSource::Touchpad(
                side,
                TouchpadAction::Touch,
            ))),
            Some(PluginSlot::Button(PressSource::Touchpad(
                side,
                TouchpadAction::Press,
            ))),
        ],
    }
}
