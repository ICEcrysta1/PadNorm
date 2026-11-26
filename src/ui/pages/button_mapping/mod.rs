//! 按钮映射工作区：只维护草稿与映射交互，基线由共享 Catalog 经 main_page 传入。

use crate::i18n::message;
mod diagram;
mod properties;
pub(in crate::ui) mod selection;
pub(in crate::ui) mod workspace;

use std::path::PathBuf;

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
use crate::mapping::GamepadButton;
use crate::mapping::NumberParameter;
use crate::mapping::StickConfig;
use crate::mapping::Target;
use crate::mapping::TouchpadAction;
use crate::mapping::TouchpadSide;
use crate::mapping::TriggerConfig;
use crate::mapping::TriggerOutput;
use crate::mapping::gamepad::controls::axes::CURVE_STRENGTH;
use crate::mapping::gamepad::controls::axes::CurveParameters;
use crate::mapping::gamepad::device::models::DeviceDefinition;
use crate::messages::Category;
use crate::plugins;
use crate::settings::catalog::Snapshot;
use crate::settings::profile::Layer;
use crate::settings::profile::PluginSlot;
use crate::settings::profile::Profile;
use crate::ui::catalog::check_icon;
use crate::ui::catalog::profile_icon;
use crate::ui::catalog::profile_name;
use crate::ui::controls;
use crate::ui::save_task;
use crate::ui::theme;
use controls::caption;
use controls::label;
use padnorm_plugin_api::ConfigValue;
use padnorm_plugin_api::ControlId;
use selection::Selection;

#[derive(Clone)]
pub(in crate::ui) struct Page {
    directory: PathBuf,
    device: &'static DeviceDefinition,
    /// 草稿对应的原始基线，保存时据此做冲突检查；外部修改刷新 Catalog 当前基线
    /// 不影响它，脏草稿因此仍能拒绝覆盖外部修改（与 Catalog 的当前基线职责不同）。
    saved: Snapshot,
    draft: Profile,
    layer: usize,
    selected: Selection,
    diagram: diagram::Diagram,
    /// 外部修改与脏草稿冲突的工作流标志：驱动"撤销并重新加载"可用；冲突本身经
    /// messages 原生弹窗通知，不再内联报错。
    conflict: bool,
}

#[derive(Debug, Clone)]
pub(in crate::ui) enum Message {
    DiagramRequested(diagram::Request),
    DiagramReady(Result<std::sync::Arc<diagram::Prepared>, String>),
    Select(Selection),
    Layer(usize),
    Binding(BindingEdit),
    TouchpadEnabled(TouchpadSide, TouchpadAction, bool),
    TouchpadBinding(TouchpadSide, TouchpadAction, BindingEdit),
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

#[derive(Debug, Clone, Copy)]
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
                if !matches!(target, Target::System { .. }) {
                    binding.pass_through_shift = false;
                }
                if matches!(target, Target::System { .. }) {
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
    pub(in crate::ui) fn new(
        directory: PathBuf,
        device: &'static DeviceDefinition,
        baseline: &Snapshot,
    ) -> Self {
        Self {
            directory,
            device,
            saved: baseline.clone(),
            draft: baseline.profile.clone(),
            layer: 0,
            selected: Selection::Button(device.input_buttons[0]),
            diagram: diagram::Diagram::new(device),
            conflict: false,
        }
    }

    pub(in crate::ui) fn dirty(&self, baseline: &Snapshot) -> bool {
        self.draft != baseline.profile
    }

    /// 基线刷新：按草稿原始基线 saved 判脏（而非 Catalog 旧快照，避免连续外部修改
    /// 恰好等于草稿时误判未脏）。未脏则跟随新基线；脏草稿保留，仅当本次同步改变路径或
    /// 内容才报外部修改冲突（仅目录索引变化不报），草稿始终不被覆盖。
    pub(in crate::ui) fn sync_baseline(&mut self, old: &Snapshot, new: &Snapshot) {
        if self.draft == self.saved.profile {
            self.draft = new.profile.clone();
            self.saved = new.clone();
            self.conflict = false;
        } else if new.path != old.path || new.profile != old.profile {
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

    pub(super) fn save(&self, baseline: &Snapshot) -> Option<Task<Message>> {
        if !self.dirty(baseline) {
            return None;
        }
        let saved = self.saved.clone();
        let draft = self.draft.clone();
        let directory = self.directory.clone();
        Some(save_task(
            Category::Mapping,
            move || saved.save(&directory, &draft).map(Box::new),
            Message::Saved,
        ))
    }

    pub(in crate::ui) fn update(&mut self, message: Message, baseline: &Snapshot) -> Task<Message> {
        match message {
            Message::DiagramRequested(request) => return self.diagram.request(request),
            Message::DiagramReady(result) => return self.diagram.ready(result),
            Message::Saved(result) => {
                if let Ok(saved) = result {
                    self.draft = saved.profile.clone();
                    self.saved = *saved;
                    self.conflict = false;
                }
            }
            Message::Select(selected) => {
                if !matches!(selected, Selection::Button(button) if self.draft.layers[self.layer].binding(button).is_none())
                {
                    self.selected = selected;
                }
            }
            Message::Layer(layer) if layer < self.draft.layers.len() => self.layer = layer,
            Message::Layer(_) => {}
            Message::Save => {}
            // 放弃草稿直接回到内存基线，零读盘；基线由 Catalog 监视保持新鲜。
            Message::Discard => {
                self.draft = baseline.profile.clone();
                self.saved = baseline.clone();
                self.conflict = false;
            }
            Message::ResetSelected => {
                for (slot, _) in plugin_slots(self.selected).into_iter().flatten() {
                    self.draft.layers[self.layer]
                        .plugin_config_mut()
                        .remove(&slot.key());
                }
                match self.selected {
                    Selection::Button(button) => {
                        *self.draft.layers[self.layer].binding_mut(button).unwrap() =
                            ButtonBinding::identity(button);
                        match button.trigger_index() {
                            Some(0) => {
                                *self.draft.layers[self.layer].left_trigger_mut() =
                                    Default::default()
                            }
                            Some(1) => {
                                *self.draft.layers[self.layer].right_trigger_mut() =
                                    Default::default()
                            }
                            _ => {}
                        }
                    }
                    Selection::LeftStick => {
                        *self.draft.layers[self.layer].left_stick_mut() = Default::default()
                    }
                    Selection::RightStick => {
                        *self.draft.layers[self.layer].right_stick_mut() = Default::default()
                    }
                    Selection::Touchpad(side) => {
                        *self.draft.layers[self.layer]
                            .touchpad_mut()
                            .unwrap()
                            .region_mut(side) = Default::default()
                    }
                }
            }
            edit => self.edit(edit),
        }
        Task::none()
    }

    fn edit(&mut self, message: Message) {
        let target_changed = matches!(
            &message,
            Message::Binding(BindingEdit::Target(_))
                | Message::TouchpadBinding(_, _, BindingEdit::Target(_))
                | Message::TouchpadEnabled(..)
                | Message::StickPlugin(_)
                | Message::TriggerPlugin(_)
        );
        match message {
            Message::PluginConfig(layer, slot, target, id, value) => {
                if layer == self.layer
                    && plugin_slots(self.selected)
                        .into_iter()
                        .flatten()
                        .any(|(selected, _)| selected == slot)
                    && let Ok(registry) = plugins::registry()
                {
                    self.draft.layers[layer].set_plugin_value(slot, target, id, value, &registry);
                }
                return;
            }
            Message::Binding(edit) => {
                if let Selection::Button(source) = self.selected {
                    edit.apply(
                        self.draft.layers[self.layer].binding_mut(source).unwrap(),
                        self.device,
                        self.layer,
                    );
                }
            }
            Message::TouchpadEnabled(side, action, enabled) => {
                let region = self.draft.layers[self.layer]
                    .touchpad_mut()
                    .unwrap()
                    .region_mut(side);
                let binding = match action {
                    TouchpadAction::Touch => &mut region.touch,
                    TouchpadAction::Press => &mut region.press,
                };
                if enabled {
                    binding.get_or_insert_with(|| {
                        ButtonBinding::identity(GamepadButton::TouchpadClick)
                    });
                } else {
                    *binding = None;
                }
            }
            Message::TouchpadBinding(side, action, edit) => {
                let region = self.draft.layers[self.layer]
                    .touchpad_mut()
                    .unwrap()
                    .region_mut(side);
                let binding = match action {
                    TouchpadAction::Touch => &mut region.touch,
                    TouchpadAction::Press => &mut region.press,
                };
                if let Some(binding) = binding {
                    edit.apply(binding, self.device, self.layer);
                }
            }
            _ => {}
        }
        match self.selected {
            Selection::LeftStick | Selection::RightStick => {
                let stick = if self.selected == Selection::LeftStick {
                    self.draft.layers[self.layer].left_stick_mut()
                } else {
                    self.draft.layers[self.layer].right_stick_mut()
                };
                match message {
                    Message::Curve(edit) => {
                        edit.apply(&mut stick.curve, &mut stick.curve_parameters)
                    }
                    Message::StickNumber(parameter, value) => parameter.edit(stick, value),
                    Message::InvertY(value) => stick.invert_y = value,
                    Message::Circular(value) => stick.circular = value,
                    Message::StickPlugin(value) => stick.plugin = value,
                    _ => {}
                }
            }
            Selection::Button(button) if button.trigger_index().is_some() => {
                let trigger = if button.trigger_index() == Some(0) {
                    self.draft.layers[self.layer].left_trigger_mut()
                } else {
                    self.draft.layers[self.layer].right_trigger_mut()
                };
                match message {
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
                }
            }
            _ => {}
        }
        if target_changed && let Ok(registry) = plugins::registry() {
            let layer = &mut self.draft.layers[self.layer];
            for (slot, _) in plugin_slots(self.selected).into_iter().flatten() {
                let key = slot.key();
                if let Some(entry) = layer.plugin_config().get(&key)
                    && layer.plugin_target(slot, &registry).as_ref() != Some(&entry.target)
                {
                    layer.plugin_config_mut().remove(&key);
                }
            }
        }
    }

    pub(in crate::ui) fn view<'a>(
        &'a self,
        baseline: &'a Snapshot,
        busy: bool,
    ) -> Element<'a, Message> {
        let can_save = !busy && self.dirty(baseline);
        let can_discard = !busy && (can_save || self.conflict);
        let header = responsive(move |size| {
            let breadcrumb = || caption(message::mapping_breadcrumb(&self.device.name));
            let title = || {
                text(message::mapping_title())
                    .font(Font {
                        weight: font::Weight::Semibold,
                        ..theme::FONT
                    })
                    .size(24)
                    .line_height(Pixels(35.0))
                    .color(theme::text_bright())
            };
            let discard = controls::button(
                row![
                    undo_icon(theme::text_primary()).opacity(if can_discard {
                        1.0_f32
                    } else {
                        0.5_f32
                    }),
                    label(message::ui_reload()).color_maybe(None::<iced::Color>),
                ]
                .spacing(7)
                .align_y(iced::Center),
                controls::ButtonTone::Standard,
            )
            .on_press_maybe(can_discard.then_some(Message::Discard));
            let save = controls::button(
                row![
                    check_icon(14, theme::success_foreground()).opacity(if can_save {
                        1.0_f32
                    } else {
                        0.5_f32
                    }),
                    label(message::ui_save_apply()).color_maybe(None::<iced::Color>),
                ]
                .spacing(7)
                .align_y(iced::Center),
                controls::ButtonTone::Success,
            )
            .on_press_maybe(can_save.then_some(Message::Save));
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
            profile_icon(true),
            label(profile_name(&catalog.active)).color(theme::text_bright()),
        ]
        .spacing(9)
        .align_y(iced::Center);
        let bar = container(
            row![
                current,
                label(message::mapping_layer()).color(theme::text_bright()),
                controls::segmented(
                    &[0, 1, 2, 3],
                    |layer| layer == self.layer,
                    move |layer| (!busy).then_some(Message::Layer(layer)),
                    controls::SegmentedAppearance::Inset,
                ),
            ]
            .spacing(12)
            .align_y(iced::Center),
        )
        .padding(12)
        .width(Fill)
        .style(|_| container::Style {
            background: Some(theme::control().into()),
            border: Border {
                radius: 6.0.into(),
                ..Border::default()
            },
            ..Default::default()
        });
        let mut body = column![header, bar].spacing(20).width(Fill).height(Fill);
        body = body.push(self.diagram.view(
            self.selected,
            &self.draft.layers[self.layer],
            &baseline.profile.layers[self.layer],
            !busy,
        ));
        controls::panel(body, theme::background())
            .padding(20)
            .into()
    }

    pub(in crate::ui) fn properties(
        &self,
        baseline: &Snapshot,
        busy: bool,
    ) -> Element<'_, Message> {
        properties::view(
            self.device,
            self.selected,
            &self.draft.layers[self.layer],
            self.layer,
            changed(
                self.selected,
                &self.draft.layers[self.layer],
                &baseline.profile.layers[self.layer],
            ),
            busy,
        )
    }
}

fn undo_icon(color: iced::Color) -> controls::Graphic {
    controls::operation_icon(action::ROTATE_CCW, 14, color)
}

fn changed(selection: Selection, profile: &Layer, saved: &Layer) -> bool {
    if plugin_slots(selection)
        .into_iter()
        .flatten()
        .any(|(slot, _)| {
            let key = slot.key();
            profile.plugin_config().get(&key) != saved.plugin_config().get(&key)
        })
    {
        return true;
    }
    match selection {
        Selection::LeftStick => profile.left_stick() != saved.left_stick(),
        Selection::RightStick => profile.right_stick() != saved.right_stick(),
        Selection::Touchpad(side) => {
            profile.touchpad().unwrap().region(side) != saved.touchpad().unwrap().region(side)
        }
        Selection::Button(button) => {
            profile.binding(button) != saved.binding(button)
                || match button.trigger_index() {
                    Some(0) => profile.left_trigger() != saved.left_trigger(),
                    Some(1) => profile.right_trigger() != saved.right_trigger(),
                    _ => false,
                }
        }
    }
}

fn plugin_slots(selection: Selection) -> [Option<(PluginSlot, &'static str)>; 2] {
    match selection {
        Selection::LeftStick => [Some((PluginSlot::Stick(0), "")), None],
        Selection::RightStick => [Some((PluginSlot::Stick(1), "")), None],
        Selection::Button(button) => [
            Some((button.plugin_slot(), message::mapping_press_mapping())),
            button
                .trigger_index()
                .map(|index| (PluginSlot::Trigger(index), message::ui_trigger())),
        ],
        Selection::Touchpad(side) => [
            Some((
                PluginSlot::touchpad(side, TouchpadAction::Touch),
                message::mapping_touch(),
            )),
            Some((
                PluginSlot::touchpad(side, TouchpadAction::Press),
                message::mapping_press(),
            )),
        ],
    }
}
