//! 按钮映射工作区：维护草稿，保存后由现有配置监视线程应用。

mod diagram;
mod profile_menu;
mod properties;
pub(in crate::ui) mod selection;
pub(in crate::ui) mod workspace;

use std::{path::PathBuf, time::Duration};

use iced::widget::{Space, column, container, responsive, row, text};
use iced::{Border, Element, Fill, Font, Pixels, Subscription, Task, font};

use crate::mapping::gamepad::controls::axes::{CURVE_STRENGTH, CurveParameters};
use crate::mapping::gamepad::device::models::DeviceDefinition;
use crate::mapping::{
    ButtonBinding, Curve, GamepadButton, NumberParameter, StickConfig, Target, TouchpadAction,
    TouchpadSide, TriggerConfig, TriggerOutput,
};
use crate::settings::{
    catalog::Snapshot,
    profile::{Layer, PluginSlot, Profile},
};
use crate::{
    assets::{action, navigation, status},
    plugins,
    ui::{controls, theme},
};
use controls::{caption, label};
use padnorm_plugin_api::{ConfigValue, ControlId};
use selection::Selection;

#[derive(Clone)]
pub(in crate::ui) struct Page {
    directory: PathBuf,
    device: &'static DeviceDefinition,
    saved: Snapshot,
    draft: Profile,
    layer: usize,
    selected: Selection,
    diagram: diagram::Diagram,
    busy: bool,
    reading: bool,
    revision: u64,
    error: Option<String>,
    read_error: Option<String>,
    saved_notice: bool,
    profile_edit: Option<ProfileNameEdit>,
}

#[derive(Clone)]
struct ProfileNameEdit {
    original: Option<String>,
    name: String,
}

#[derive(Debug, Clone)]
pub(in crate::ui) enum Message {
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
    Activate(String),
    NewProfile,
    ImportProfile,
    ProfileName(String),
    CancelProfile,
    SubmitProfileName,
    ProfileAction(String, profile_menu::Action),
    Tick,
    Loaded(u64, Result<Box<Snapshot>, String>),
    Written(Result<Box<Snapshot>, String>),
    Exported(Result<Option<()>, String>),
    Imported(Result<Option<Box<Snapshot>>, String>),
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
                if target
                    .validate_for_device(device, i18n!(mapping_target))
                    .is_ok()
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
    pub(in crate::ui) fn new(directory: PathBuf, saved: Snapshot) -> Self {
        let device = saved.device;
        Self {
            directory,
            device,
            draft: saved.profile.clone(),
            layer: 0,
            saved,
            selected: Selection::Button(device.input_buttons[0]),
            diagram: diagram::Diagram::new(device),
            busy: false,
            reading: false,
            revision: 0,
            error: None,
            read_error: None,
            saved_notice: false,
            profile_edit: None,
        }
    }

    fn dirty(&self) -> bool {
        self.draft != self.saved.profile
    }

    pub(in crate::ui) fn subscription(&self) -> Subscription<Message> {
        iced::time::every(Duration::from_secs(1)).map(|_| Message::Tick)
    }

    pub(in crate::ui) fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Tick if !self.busy && !self.reading => {
                self.reading = true;
                let directory = self.directory.clone();
                let device = self.device;
                let revision = self.revision;
                return Task::perform(
                    async move {
                        Snapshot::read(&directory, device)
                            .map(Box::new)
                            .map_err(|error| error.to_string())
                    },
                    move |result| Message::Loaded(revision, result),
                );
            }
            Message::Tick => {}
            Message::Loaded(revision, result) => {
                self.reading = false;
                if self.busy || revision != self.revision {
                    return Task::none();
                }
                match result {
                    Ok(snapshot) if !self.dirty() => {
                        if self
                            .profile_edit
                            .as_ref()
                            .and_then(|edit| edit.original.as_ref())
                            .is_some_and(|name| {
                                !snapshot.settings.devices[self.device.id]
                                    .profiles
                                    .contains(name)
                            })
                        {
                            self.profile_edit = None;
                        }
                        self.read_error = None;
                        self.draft = snapshot.profile.clone();
                        self.saved = *snapshot;
                    }
                    Ok(snapshot) => {
                        self.read_error = None;
                        if snapshot.path != self.saved.path
                            || snapshot.profile != self.saved.profile
                        {
                            self.error = Some(i18n!(profile_external_change).into());
                        }
                    }
                    Err(error) => self.read_error = Some(error),
                }
            }
            Message::Written(result) => {
                self.busy = false;
                match result {
                    Ok(saved) => {
                        self.draft = saved.profile.clone();
                        self.saved = *saved;
                        self.error = None;
                        self.read_error = None;
                        self.saved_notice = true;
                        self.profile_edit = None;
                    }
                    Err(error) => self.error = Some(error),
                }
            }
            Message::Exported(result) => {
                self.busy = false;
                match result {
                    Ok(Some(())) => {
                        self.error = None;
                    }
                    Ok(None) => {}
                    Err(error) => self.error = Some(error),
                }
            }
            Message::Imported(result) => {
                self.busy = false;
                match result {
                    Ok(Some(saved)) => return self.update(Message::Written(Ok(saved))),
                    Ok(None) => {}
                    Err(error) => self.error = Some(error),
                }
            }
            Message::Select(selected) => {
                if !matches!(selected, Selection::Button(button) if self.draft.layers[self.layer].binding(button).is_none())
                {
                    self.selected = selected;
                }
            }
            _ if self.busy => {}
            Message::Layer(layer) if layer < self.draft.layers.len() => self.layer = layer,
            Message::Layer(_) => {}
            Message::Save if self.dirty() => {
                self.busy = true;
                self.revision += 1;
                let saved = self.saved.clone();
                let directory = self.directory.clone();
                let draft = self.draft.clone();
                return Task::perform(
                    async move {
                        saved
                            .save(&directory, &draft)
                            .map(Box::new)
                            .map_err(|error| error.to_string())
                    },
                    Message::Written,
                );
            }
            Message::Save => {}
            Message::Activate(name)
                if !self.dirty() && name != self.saved.settings.devices[self.device.id].active =>
            {
                self.busy = true;
                self.revision += 1;
                let saved = self.saved.clone();
                let directory = self.directory.clone();
                return Task::perform(
                    async move {
                        saved
                            .activate(&directory, &name)
                            .map(Box::new)
                            .map_err(|error| error.to_string())
                    },
                    Message::Written,
                );
            }
            Message::Activate(_) => {}
            Message::ProfileAction(name, action)
                if !self.dirty()
                    && self.profile_edit.is_none()
                    && self.saved.settings.devices[self.device.id]
                        .profiles
                        .contains(&name) =>
            {
                if matches!(action, profile_menu::Action::Rename) {
                    if !name.eq_ignore_ascii_case("default.yaml") {
                        self.profile_edit = Some(ProfileNameEdit {
                            name: profile_name(&name).to_owned(),
                            original: Some(name),
                        });
                        return iced::widget::operation::focus("profile-name-editor")
                            .chain(iced::widget::operation::select_all("profile-name-editor"));
                    }
                    return Task::none();
                }
                self.busy = true;
                self.revision += 1;
                let saved = self.saved.clone();
                let directory = self.directory.clone();
                if matches!(action, profile_menu::Action::Export) {
                    return Task::perform(
                        async move {
                            tokio::task::spawn_blocking(move || {
                                let Some(path) = profile_menu::export_path(&name)? else {
                                    return Ok(None);
                                };
                                saved.export(&directory, &name, &path)?;
                                Ok(Some(()))
                            })
                            .await
                            .map_err(|error| error.to_string())?
                            .map_err(|error: std::io::Error| error.to_string())
                        },
                        Message::Exported,
                    );
                }
                return Task::perform(
                    async move {
                        match action {
                            profile_menu::Action::Copy => saved.copy(&directory, &name),
                            profile_menu::Action::Reset => saved.reset(&directory, &name),
                            profile_menu::Action::Delete => saved.delete(&directory, &name),
                            profile_menu::Action::Rename | profile_menu::Action::Export => {
                                unreachable!()
                            }
                        }
                        .map(Box::new)
                        .map_err(|error| error.to_string())
                    },
                    Message::Written,
                );
            }
            Message::NewProfile if !self.dirty() && self.profile_edit.is_none() => {
                self.profile_edit = Some(ProfileNameEdit {
                    original: None,
                    name: String::new(),
                });
                return iced::widget::operation::focus("profile-name-editor");
            }
            Message::ImportProfile if !self.dirty() && self.profile_edit.is_none() => {
                self.busy = true;
                self.revision += 1;
                let saved = self.saved.clone();
                let directory = self.directory.clone();
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let Some(path) = profile_menu::import_path()? else {
                                return Ok(None);
                            };
                            saved
                                .import(&directory, &path)
                                .map(|snapshot| Some(Box::new(snapshot)))
                        })
                        .await
                        .map_err(|error| error.to_string())?
                        .map_err(|error: std::io::Error| error.to_string())
                    },
                    Message::Imported,
                );
            }
            Message::ProfileName(name) if self.profile_edit.is_some() => {
                self.profile_edit.as_mut().unwrap().name = name;
            }
            Message::CancelProfile => self.profile_edit = None,
            Message::SubmitProfileName if !self.dirty() => {
                let Some(edit) = self
                    .profile_edit
                    .clone()
                    .filter(|edit| !edit.name.trim().is_empty())
                else {
                    return Task::none();
                };
                self.busy = true;
                self.revision += 1;
                let saved = self.saved.clone();
                let directory = self.directory.clone();
                return Task::perform(
                    async move {
                        match edit.original {
                            Some(original) => saved.rename(&directory, &original, &edit.name),
                            None => saved.create(&directory, &edit.name),
                        }
                        .map(Box::new)
                        .map_err(|error| error.to_string())
                    },
                    Message::Written,
                );
            }
            Message::Discard => {
                self.busy = true;
                self.revision += 1;
                let directory = self.directory.clone();
                let device = self.device;
                return Task::perform(
                    async move {
                        Snapshot::read(&directory, device)
                            .map(Box::new)
                            .map_err(|error| error.to_string())
                    },
                    Message::Written,
                );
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
        self.saved_notice = false;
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

    pub(in crate::ui) fn profiles(&self) -> Element<'_, Message> {
        let catalog = &self.saved.settings.devices[self.device.id];
        let editable = !self.busy && !self.dirty();
        let enabled = editable && self.profile_edit.is_none();
        let add = profile_menu::add(enabled);
        let mut content = column![
            row![
                caption(i18n!(profile_list_title)),
                Space::new().width(Fill),
                add
            ]
            .align_y(iced::Center),
        ]
        .spacing(14)
        .width(Fill);
        let entries = catalog.profiles.iter().map(|name| {
            if let Some(edit) = &self.profile_edit
                && edit.original.as_ref() == Some(name)
            {
                return profile_menu::editor(&edit.name, editable, self.busy);
            }
            let active = name == &catalog.active;
            let entry = controls::button(
                row![
                    profile_icon(active),
                    label(profile_name(name))
                        .color(if active {
                            theme::text_primary()
                        } else {
                            theme::text()
                        })
                        .width(Fill),
                ]
                .spacing(8)
                .align_y(iced::Center),
                controls::ButtonTone::Text,
            )
            .width(Fill)
            .on_press_maybe((enabled && !active).then(|| Message::Activate(name.clone())));
            row![
                entry,
                profile_menu::view(name, enabled, catalog.profiles.len() > 1)
            ]
            .spacing(8)
            .align_y(iced::Center)
            .into()
        });
        content = content.push(column(entries).spacing(14));
        if let Some(edit) = &self.profile_edit
            && edit.original.is_none()
        {
            content = content.push(profile_menu::editor(&edit.name, editable, self.busy));
        }
        if self.dirty() {
            content = content.push(caption(i18n!(profile_actions_hint)));
        }
        content.into()
    }

    pub(in crate::ui) fn view(&self) -> Element<'_, Message> {
        let header = responsive(move |size| {
            let breadcrumb = || caption(i18n!(mapping_breadcrumb, self.device.name));
            let title = || {
                text(i18n!(mapping_title))
                    .font(Font {
                        weight: font::Weight::Semibold,
                        ..theme::FONT
                    })
                    .size(24)
                    .line_height(Pixels(35.0))
                    .color(theme::text_bright())
            };
            let can_discard =
                !self.busy && (self.dirty() || self.error.is_some() || self.read_error.is_some());
            let can_save = !self.busy && self.dirty();
            let discard = controls::button(
                row![
                    undo_icon(theme::text_primary()).opacity(if can_discard {
                        1.0_f32
                    } else {
                        0.5_f32
                    }),
                    label(i18n!(ui_reload)).color_maybe(None::<iced::Color>),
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
                    label(i18n!(ui_save_apply)).color_maybe(None::<iced::Color>),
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
        let status = if self.busy {
            i18n!(ui_processing)
        } else if self.dirty() {
            i18n!(mapping_dirty)
        } else if self.saved_notice {
            i18n!(mapping_saved)
        } else {
            i18n!(mapping_loaded)
        };
        let bar_content = responsive(move |size| {
            let catalog = &self.saved.settings.devices[self.device.id];
            let current = row![
                profile_icon(true),
                label(profile_name(&catalog.active))
                    .color(theme::text_bright())
                    .width(Fill),
            ]
            .spacing(9)
            .align_y(iced::Center)
            .width(Fill);
            let status = caption(status).color(if self.dirty() {
                theme::warning()
            } else {
                theme::text()
            });
            if size.width < 480.0 {
                column![
                    current,
                    row![Space::new().width(Fill), status]
                        .spacing(10)
                        .align_y(iced::alignment::Vertical::Center)
                ]
                .spacing(8)
                .into()
            } else {
                row![current, status,]
                    .spacing(10)
                    .align_y(iced::alignment::Vertical::Center)
                    .into()
            }
        })
        .height(iced::Shrink);
        let layer_selector = row![
            caption(i18n!(mapping_edit_layer)),
            controls::segmented(
                &[0, 1, 2, 3],
                |layer| layer == self.layer,
                |layer| (!self.busy).then_some(Message::Layer(layer)),
                controls::SegmentedAppearance::Inset,
            ),
        ]
        .spacing(12)
        .align_y(iced::alignment::Vertical::Center);
        let bar = container(column![bar_content, layer_selector].spacing(10))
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
        let mut body = column![header, bar].spacing(16).width(Fill).height(Fill);
        if let Some(error) = self.error.as_ref().or(self.read_error.as_ref()) {
            body = body.push(caption(error).color(theme::warning()));
        }
        let visual = column![
            self.diagram.view(
                self.selected,
                &self.draft.layers[self.layer],
                &self.saved.profile.layers[self.layer],
            ),
            container(caption(i18n!(mapping_legend))).height(20),
        ]
        .spacing(10)
        .height(Fill);
        body = body.push(visual);
        controls::panel(body, theme::background())
            .padding(20)
            .into()
    }

    pub(in crate::ui) fn properties(&self) -> Element<'_, Message> {
        properties::view(
            self.device,
            self.selected,
            &self.draft.layers[self.layer],
            self.layer,
            changed(
                self.selected,
                &self.draft.layers[self.layer],
                &self.saved.profile.layers[self.layer],
            ),
            self.busy,
        )
    }
}

fn check_icon(size: u32, color: iced::Color) -> controls::Graphic {
    controls::operation_icon(action::CHECK, size, color)
}

fn undo_icon(color: iced::Color) -> controls::Graphic {
    controls::operation_icon(action::ROTATE_CCW, 14, color)
}

fn profile_name(filename: &str) -> &str {
    if filename == "default.yaml" {
        i18n!(profile_default)
    } else {
        &filename[..filename.len() - 5]
    }
}

fn profile_icon(active: bool) -> controls::Graphic {
    let (icon, color) = if active {
        (status::CIRCLE_DOT, theme::curve())
    } else {
        (navigation::FILE, theme::axis())
    };
    controls::operation_icon(icon, 14, color)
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
            Some((button.plugin_slot(), i18n!(mapping_press_mapping))),
            button
                .trigger_index()
                .map(|index| (PluginSlot::Trigger(index), i18n!(ui_trigger))),
        ],
        Selection::Touchpad(side) => [
            Some((
                PluginSlot::touchpad(side, TouchpadAction::Touch),
                i18n!(mapping_touch),
            )),
            Some((
                PluginSlot::touchpad(side, TouchpadAction::Press),
                i18n!(mapping_press),
            )),
        ],
    }
}
