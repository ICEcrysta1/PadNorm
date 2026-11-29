//! 按键、摇杆、扳机与触摸板分区属性视图；编辑消息交给映射页面维护草稿。

use crate::i18n::message;
use std::sync::OnceLock;

use iced::Border;
use iced::Element;
use iced::Fill;
use iced::alignment;
use iced::widget::Column;
use iced::widget::Space;
use iced::widget::column;
use iced::widget::container;
use iced::widget::row;
use padnorm_plugin_api::ControlDeclaration;
use padnorm_plugin_api::ControlId;
use padnorm_plugin_api::Manifest;

use crate::assets::navigation;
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
use crate::mapping::gamepad::controls::axes::CURVE_POINT_COUNT;
use crate::mapping::gamepad::controls::axes::CURVE_STRENGTH;
use crate::mapping::gamepad::controls::axes::CurveParameters;
use crate::mapping::gamepad::device::models::DeviceDefinition;
use crate::mapping::gamepad::device::models::InputCapabilities;
use crate::mapping::keyboard::Key as KeyboardKey;
use crate::mapping::mouse::Action as MouseAction;
use crate::mapping::system::Button as SystemButton;
use crate::plugins::ButtonTarget;
use crate::plugins::Registry;
use crate::plugins::StickTarget;
use crate::plugins::TriggerTarget;
use crate::settings::profile::Layer;
use crate::settings::profile::PluginSlot;
use crate::ui::controls;
use crate::ui::theme::Palette;
use crate::ui::theme::{self};
use controls::caption;
use controls::label as body;

use super::BindingEdit;
use super::CurveEdit;
use super::Message;
use super::selection::Selection;
use super::selection::button_icon;
use super::selection::target_icon;
use crate::i18n::button_label;
use crate::i18n::localized_text;
use crate::i18n::milliseconds;
use crate::i18n::percent;
use crate::i18n::sensitivity;
use crate::mapping::gamepad::Axis;
use crate::mapping::gamepad::AxisConfig;
use crate::mapping::gamepad::PressSource;

const CURVES: [Curve; 4] = [Curve::Linear, Curve::EaseIn, Curve::EaseOut, Curve::Custom];

fn plugin_label(key: &ControlId, declaration: Option<(&Manifest, &ControlDeclaration)>) -> String {
    let Some((manifest, control)) = declaration else {
        return message::err_plugin_unloaded(&key.plugin, &key.id);
    };
    let default_language = manifest.default_language.as_deref();
    crate::i18n::display::control_title(
        localized_text(&manifest.name, default_language),
        localized_text(&control.name, default_language),
    )
}

fn axis_plugin_picker<'a, T: Clone + PartialEq + 'a>(
    palette: Palette,
    options: &[T],
    selected: Option<&T>,
    used: &[&T],
    label: impl Fn(&T) -> String + 'a,
    on_select: Option<impl Fn(Option<T>) -> Message + 'a>,
) -> Element<'a, Message> {
    let options: Vec<_> = std::iter::once(None)
        .chain(
            options
                .iter()
                .filter(|target| !used.contains(target))
                .cloned()
                .map(Some),
        )
        .collect();
    controls::field(
        palette,
        message::mapping_additional_plugins(),
        controls::select(
            palette,
            &options,
            Some(selected.cloned()),
            on_select,
            move |target| {
                target
                    .as_ref()
                    .map_or_else(|| message::mapping_no_plugin().to_owned(), &label)
            },
            [10, 12],
            (theme::TEXT_SIZE, theme::TEXT_LINE_HEIGHT),
        ),
    )
    .into()
}

const TRIGGER_OUTPUTS: [TriggerOutput; 2] = [TriggerOutput::Analog, TriggerOutput::Digital];

pub(super) fn view<'a>(
    palette: Palette,
    (device, capabilities): (&'static DeviceDefinition, InputCapabilities),
    selection: Selection,
    profile: &'a Layer,
    layer: usize,
    dirty: bool,
    busy: bool,
    registry: &'a Registry,
    icons: &'a crate::ui::pages::plugin::ButtonIcons,
) -> Element<'a, Message> {
    let (kind, reset) = match selection {
        Selection::LeftStick | Selection::RightStick => {
            (message::ui_stick(), message::mapping_reset_stick())
        }
        Selection::Button(button) if button.trigger_axis().is_some() => {
            (message::ui_trigger(), message::mapping_reset_trigger())
        }
        Selection::Button(_) => (message::ui_button(), message::mapping_reset_button()),
        Selection::Touchpad(_) => (message::ui_touchpad(), message::mapping_reset_region()),
    };
    let kind = match selection {
        Selection::Button(button) => match profile.binding(button).unwrap().target {
            Target::Keyboard { .. } => message::ui_keyboard(),
            Target::Mouse { .. } => message::ui_mouse(),
            Target::System { .. } => message::ui_system(),
            Target::Plugin { .. } => message::ui_plugin(),
            _ => kind,
        },
        _ => kind,
    };
    let selected = controls::selection_summary(
        palette,
        controls::Graphic::square(selection.icon(palette, device), 42).into(),
        selection.label(device),
        None::<&str>,
    );

    let heading = row![
        body(palette, message::mapping_properties(&kind)).color(palette.text_bright),
        Space::new().width(Fill),
        controls::operation_icon(navigation::SLIDERS_HORIZONTAL, 15, palette.text),
    ]
    .spacing(8)
    .align_y(alignment::Vertical::Center);
    let mut content = column![heading, selected, controls::divider(palette),]
        .spacing(14)
        .width(Fill);
    if let Some(axis) = selection.axis() {
        let others = profile.axes().filter(|(other, _)| *other != axis);
        content = match profile.axis(axis) {
            AxisConfig::Stick(config) => content.push(stick_fields(
                palette,
                config,
                &others
                    .filter_map(|(_, config)| match config {
                        AxisConfig::Stick(config) => config.plugin.as_ref(),
                        _ => None,
                    })
                    .collect::<Vec<_>>(),
                axis == Axis::LeftStick,
                busy,
                registry,
            )),
            AxisConfig::Trigger(config) => content
                .push(trigger_fields(
                    palette,
                    config,
                    &others
                        .filter_map(|(_, config)| match config {
                            AxisConfig::Trigger(config) => config.plugin.as_ref(),
                            _ => None,
                        })
                        .collect::<Vec<_>>(),
                    busy,
                    device.is_xbox(),
                    registry,
                ))
                .push(controls::divider(palette))
                .push(body(palette, message::mapping_press_mapping()).color(palette.text)),
        };
    }
    content = match selection {
        Selection::Touchpad(side) => content.push(touchpad_fields(
            palette, device, side, profile, layer, busy, registry, icons,
        )),
        Selection::Button(button) => content.push(
            binding_fields(
                palette,
                device,
                profile.binding(button).unwrap().clone(),
                button,
                layer,
                busy,
                true,
                registry,
                icons,
            )
            .map(move |edit| Message::Binding(button.into(), edit)),
        ),
        Selection::LeftStick | Selection::RightStick => content,
    };

    let mut forms = Vec::new();
    for slot in super::plugin_slots(selection).into_iter().flatten() {
        let Some(target) = profile.plugin_target(slot) else {
            continue;
        };
        let label = match slot {
            PluginSlot::Axis(axis) if axis.kind() == padnorm_plugin_api::AxisKind::Trigger => {
                message::ui_trigger()
            }
            PluginSlot::Axis(_) => "",
            PluginSlot::Button(PressSource::Touchpad(_, TouchpadAction::Touch)) => {
                message::mapping_touch()
            }
            PluginSlot::Button(PressSource::Touchpad(_, TouchpadAction::Press)) => {
                message::mapping_press()
            }
            PluginSlot::Button(_) => message::mapping_press_mapping(),
        };
        let fields: Vec<_> = profile.plugin_fields(slot, target, registry).collect();
        if !fields.is_empty() {
            forms.push((slot, label, target, fields));
        }
    }
    if !forms.is_empty() {
        let titles = forms.len() > 1;
        content = content
            .push(controls::divider(palette))
            .push(body(palette, message::plugin_configuration()).color(palette.text));
        for (slot, label, target, fields) in forms {
            let default_language = registry
                .manifests()
                .iter()
                .find(|manifest| manifest.guid == target.plugin)
                .and_then(|manifest| manifest.default_language.as_deref());
            let ids: Vec<_> = fields.iter().map(|field| field.id.clone()).collect();
            content = content.push(super::super::plugin::configuration::view(
                palette,
                titles.then_some(label),
                &fields,
                default_language,
                Some((device, capabilities)),
                busy,
                move |index, control| {
                    Message::PluginConfig(
                        layer,
                        slot,
                        target.clone(),
                        ids[index].clone(),
                        (&control).into(),
                    )
                },
            ));
        }
    }

    let status: Element<'_, Message> = if dirty {
        controls::notice(
            palette,
            if matches!(selection, Selection::Touchpad(_)) {
                message::mapping_region_dirty()
            } else {
                message::mapping_property_dirty()
            },
            message::mapping_apply_hint(),
        )
        .into()
    } else {
        column![
            caption(palette, message::mapping_settings_saved()).color(palette.success_text),
            caption(palette, message::mapping_edit_apply_hint()),
        ]
        .spacing(5)
        .into()
    };
    let footer = column![
        if busy {
            column![
                caption(palette, message::profile_processing()),
                caption(palette, message::ui_please_wait())
            ]
            .spacing(5)
            .into()
        } else {
            status
        },
        controls::button(
            palette,
            container(
                row![
                    super::undo_icon(palette.text).opacity(if busy { 0.5_f32 } else { 1.0_f32 }),
                    body(palette, reset),
                ]
                .spacing(8)
                .align_y(alignment::Vertical::Center)
            )
            .center_x(Fill),
            controls::ButtonTone::Outline,
        )
        .width(Fill)
        .height(40)
        .padding([10, 0])
        .on_press_maybe((!busy).then_some(Message::ResetSelected)),
    ]
    .spacing(16)
    .width(Fill);

    controls::property_panel(palette, content, footer)
}

fn touchpad_fields<'a>(
    palette: Palette,
    device: &'static DeviceDefinition,
    side: TouchpadSide,
    profile: &Layer,
    layer: usize,
    busy: bool,
    registry: &'a Registry,
    icons: &'a crate::ui::pages::plugin::ButtonIcons,
) -> Column<'a, Message> {
    let mapped = message::mapping_mapped();
    let mut content = Column::new().spacing(14).width(Fill);
    for action in TouchpadAction::ALL {
        let label = match action {
            TouchpadAction::Touch => message::mapping_touch(),
            TouchpadAction::Press => message::mapping_press(),
        };
        let source = PressSource::Touchpad(side, action);
        let binding = profile.binding(source).cloned();
        let is_mapped = binding.is_some();
        let mut behavior = column![controls::field(
            palette,
            label,
            controls::segmented(
                palette,
                &[message::mapping_unmapped(), mapped],
                move |option| (option == mapped) == is_mapped,
                move |option| {
                    (!busy).then_some(Message::TouchpadEnabled(side, action, option == mapped))
                },
                controls::SegmentedAppearance::Inset,
            ),
        )]
        .spacing(9)
        .width(Fill);
        if let Some(binding) = binding {
            behavior = behavior.push(
                binding_fields(
                    palette,
                    device,
                    binding,
                    GamepadButton::TouchpadClick,
                    layer,
                    busy,
                    false,
                    registry,
                    icons,
                )
                .map(move |edit| Message::Binding(source, edit)),
            );
        }
        content = content.push(behavior);
    }
    content
}

fn output_type(
    palette: Palette,
    target: Target,
    default_button: GamepadButton,
    layer: usize,
    busy: bool,
    first_plugin: Option<ButtonTarget>,
) -> Element<'static, BindingEdit> {
    let options = [
        message::mapping_type_gamepad(),
        message::mapping_type_keyboard(),
        message::ui_mouse(),
        message::ui_system(),
        message::mapping_type_plugin(),
    ];
    let [gamepad, keyboard, mouse, system, plugin] = options;
    let selected = match target {
        Target::Gamepad { .. } => gamepad,
        Target::Keyboard { .. } => keyboard,
        Target::Mouse { .. } => mouse,
        Target::System { .. } => system,
        Target::Plugin { .. } => plugin,
    };
    controls::segmented(
        palette,
        &options,
        move |kind| kind == selected,
        move |kind| {
            if busy {
                return None;
            }
            match kind {
                kind if kind == gamepad => Some(BindingEdit::Target(match target {
                    Target::Gamepad { .. } => target.clone(),
                    _ => default_button.into(),
                })),
                kind if kind == keyboard => Some(BindingEdit::Target(match target {
                    Target::Keyboard { .. } => target.clone(),
                    _ => Target::Keyboard {
                        keyboard: KeyboardKey::W,
                    },
                })),
                kind if kind == mouse => Some(BindingEdit::Target(match target {
                    Target::Mouse { .. } => target.clone(),
                    _ => Target::Mouse {
                        mouse: MouseAction::Left,
                    },
                })),
                kind if kind == system => Some(BindingEdit::Target(match target {
                    Target::System { .. } => target.clone(),
                    _ => Target::System {
                        system: system_targets(layer)[0],
                    },
                })),
                kind if kind == plugin => match target {
                    Target::Plugin { .. } => Some(BindingEdit::Target(target.clone())),
                    _ => first_plugin
                        .clone()
                        .map(|plugin| BindingEdit::Target(Target::Plugin { plugin })),
                },
                _ => None,
            }
        },
        controls::SegmentedAppearance::Inset,
    )
    .into()
}

fn binding_fields<'a>(
    palette: Palette,
    device: &'static DeviceDefinition,
    binding: ButtonBinding,
    default_button: GamepadButton,
    layer: usize,
    busy: bool,
    show_labels: bool,
    registry: &'a Registry,
    icons: &'a crate::ui::pages::plugin::ButtonIcons,
) -> Element<'a, BindingEdit> {
    let system_target = matches!(binding.target, Target::System { .. });
    let mut behavior =
        column![body(palette, message::mapping_behavior()).color(palette.text)].spacing(12);
    if !system_target {
        behavior = behavior.push(toggle_row(
            palette,
            message::mapping_turbo(),
            message::mapping_turbo_hint(),
            binding.turbo,
            BindingEdit::Turbo(!binding.turbo),
            busy,
        ));
    }
    if binding.turbo && !system_target {
        behavior = behavior.push(
            number_fields(
                palette,
                &binding,
                &[
                    NumberField::new(
                        ButtonBinding::TURBO_INTERVAL,
                        message::mapping_turbo_period(),
                        1.0,
                        milliseconds,
                    )
                    .with_slider_max(1000.0),
                    NumberField::new(
                        ButtonBinding::TURBO_JITTER,
                        message::mapping_turbo_jitter(),
                        1.0,
                        milliseconds,
                    ),
                ],
                BindingEdit::Number,
                busy,
            )
            .spacing(12),
        );
    }
    behavior = behavior.push(toggle_row(
        palette,
        message::mapping_toggle_mode(),
        if system_target {
            message::mapping_shift_toggle_hint()
        } else {
            message::mapping_toggle_hint()
        },
        binding.toggle,
        BindingEdit::Toggle(!binding.toggle),
        busy,
    ));
    if system_target {
        behavior = behavior.push(toggle_row(
            palette,
            message::mapping_pass_through_shift(),
            message::mapping_pass_through_shift_hint(),
            binding.pass_through_shift,
            BindingEdit::PassThroughShift(!binding.pass_through_shift),
            busy,
        ));
    }
    let output_type = output_type(
        palette,
        binding.target.clone(),
        default_button,
        layer,
        busy,
        registry.button_targets().first().cloned(),
    );
    let target = match binding.target {
        Target::Gamepad { gamepad } => controls::icon_select(
            palette,
            device.kind.output_buttons(),
            Some(gamepad),
            (!busy).then_some(|button: GamepadButton| BindingEdit::Target(button.into())),
            |button| button_label(*button, device).to_owned(),
            move |button| button_icon(palette, button, device).into(),
        ),
        Target::Keyboard { keyboard } => controls::icon_select(
            palette,
            KeyboardKey::ALL,
            Some(keyboard),
            (!busy).then_some(|keyboard| BindingEdit::Target(Target::Keyboard { keyboard })),
            ToString::to_string,
            move |keyboard| target_icon(palette, &Target::Keyboard { keyboard }, device, icons),
        ),
        Target::Mouse { mouse } => controls::icon_select(
            palette,
            MouseAction::ALL,
            Some(mouse),
            (!busy).then_some(|mouse| BindingEdit::Target(Target::Mouse { mouse })),
            ToString::to_string,
            move |mouse| target_icon(palette, &Target::Mouse { mouse }, device, icons),
        ),
        Target::System { system } => controls::icon_select(
            palette,
            system_targets(layer),
            Some(system),
            (!busy).then_some(|system| BindingEdit::Target(Target::System { system })),
            ToString::to_string,
            move |system| target_icon(palette, &Target::System { system }, device, icons),
        ),
        Target::Plugin { plugin } => controls::icon_select(
            palette,
            registry.button_targets(),
            Some(plugin),
            (!busy).then_some(|plugin| BindingEdit::Target(Target::Plugin { plugin })),
            move |target| plugin_label(target.key(), target.declaration(registry)),
            move |plugin| target_icon(palette, &Target::Plugin { plugin }, device, icons),
        ),
    };
    let (output_type, target) = if show_labels {
        (
            controls::field(palette, message::mapping_type(), output_type).into(),
            controls::field(palette, message::mapping_mapped_to(), target).into(),
        )
    } else {
        (output_type, target)
    };
    column![
        column![output_type, target]
            .spacing(if show_labels { 14 } else { 9 })
            .width(Fill),
        controls::divider(palette),
        behavior,
    ]
    .spacing(14)
    .width(Fill)
    .into()
}

fn system_targets(layer: usize) -> &'static [SystemButton] {
    static TARGETS: OnceLock<[Vec<SystemButton>; 4]> = OnceLock::new();
    &TARGETS.get_or_init(|| {
        std::array::from_fn(|layer| {
            SystemButton::ALL
                .iter()
                .copied()
                .filter(|system| system.layer() != layer)
                .collect()
        })
    })[layer]
}

fn stick_fields<'a>(
    palette: Palette,
    config: &StickConfig,
    other: &[&StickTarget],
    left: bool,
    busy: bool,
    registry: &'a Registry,
) -> Column<'a, Message> {
    let boundaries = [config.inner_deadzone / 100.0, config.outer_deadzone / 100.0];
    let (points, markers) = if config.curve == Curve::Custom {
        config
            .curve_parameters
            .preview(boundaries, config.sensitivity, |strength| {
                config.response_at(strength)
            })
    } else {
        (config.response_curve(), Vec::new())
    };
    let output = if left {
        message::mapping_left_stick()
    } else {
        message::mapping_right_stick()
    };
    let fixed_output = container(body(palette, output))
        .width(Fill)
        .height(40)
        .padding([10, 12])
        .style(move |_| container::Style {
            background: Some(palette.background.into()),
            border: Border {
                color: palette.control_outline,
                width: 1.0,
                radius: 6.0.into(),
            },
            ..container::Style::default()
        });
    column![
        axis_plugin_picker(
            palette,
            registry.sticks(),
            config.plugin.as_ref(),
            other,
            move |target| plugin_label(target.key(), target.declaration(registry)),
            (!busy).then_some(Message::StickPlugin),
        ),
        controls::field(palette, message::mapping_output_mode(), fixed_output),
        curve_selector(palette, config.curve, busy),
        controls::curve_preview(
            palette,
            points,
            markers,
            Vec::new(),
            boundaries,
            curve_drag(config.curve, boundaries, config.sensitivity, busy),
        ),
        curve_fields(palette, config.curve, &config.curve_parameters, busy),
        controls::divider(palette),
        number_fields(
            palette,
            config,
            &[
                NumberField::new(
                    StickConfig::INNER_DEADZONE,
                    message::mapping_inner_deadzone(),
                    1.0,
                    percent
                ),
                NumberField::new(
                    StickConfig::OUTER_DEADZONE,
                    message::mapping_outer_deadzone(),
                    1.0,
                    percent
                ),
                NumberField::new(
                    StickConfig::SENSITIVITY,
                    message::mapping_sensitivity(),
                    0.01,
                    sensitivity
                )
                .with_slider_max(2.0),
            ],
            Message::StickNumber,
            busy,
        ),
        column![
            body(palette, message::mapping_stick_advanced()).color(palette.text),
            toggle_row(
                palette,
                message::mapping_invert_y(),
                message::mapping_invert_y_hint(),
                config.invert_y,
                Message::InvertY(!config.invert_y),
                busy,
            ),
            toggle_row(
                palette,
                message::mapping_circular(),
                message::mapping_circular_hint(),
                config.circular,
                Message::Circular(!config.circular),
                busy,
            ),
        ]
        .spacing(12),
    ]
    .spacing(14)
    .width(Fill)
}

fn trigger_fields<'a>(
    palette: Palette,
    config: &TriggerConfig,
    other: &[&TriggerTarget],
    busy: bool,
    xbox: bool,
    registry: &'a Registry,
) -> Column<'a, Message> {
    let native_threshold =
        xbox.then_some(crate::mapping::gamepad::device::models::XBOX_TRIGGER_THRESHOLD);
    let boundaries = [config.inner_deadzone / 100.0, config.outer_deadzone / 100.0];
    let (points, markers, digital, output_unknown) = if config.curve == Curve::Custom {
        let (points, markers) = config
            .curve_parameters
            .preview(boundaries, 1.0, |strength| config.response_at(strength));
        let digital = if config.output_mode == TriggerOutput::Digital {
            config.response_curve(native_threshold)
        } else {
            Some(Vec::new())
        };
        let output_unknown = digital.is_none();
        (points, markers, digital.unwrap_or_default(), output_unknown)
    } else {
        let samples = config.response_curve(native_threshold);
        let output_unknown = samples.is_none();
        (
            samples.unwrap_or_default(),
            Vec::new(),
            Vec::new(),
            output_unknown,
        )
    };
    let mut content = column![
        axis_plugin_picker(
            palette,
            registry.triggers(),
            config.plugin.as_ref(),
            other,
            move |target| plugin_label(target.key(), target.declaration(registry)),
            (!busy).then_some(Message::TriggerPlugin),
        ),
        controls::field(
            palette,
            message::mapping_output_mode(),
            controls::select(
                palette,
                &TRIGGER_OUTPUTS,
                Some(config.output_mode),
                (!busy).then_some(Message::TriggerOutput),
                ToString::to_string,
                [10, 12],
                (theme::TEXT_SIZE, theme::TEXT_LINE_HEIGHT),
            ),
        ),
        curve_selector(palette, config.curve, busy),
        controls::curve_preview(
            palette,
            points,
            markers,
            digital,
            boundaries,
            curve_drag(config.curve, boundaries, 1.0, busy),
        ),
    ]
    .spacing(14)
    .width(Fill);
    if output_unknown {
        content = content.push(caption(palette, message::mapping_digital_trigger_hint()));
    } else if config.curve == Curve::Custom && config.output_mode == TriggerOutput::Digital {
        content = content.push(caption(palette, message::mapping_custom_digital_preview()));
    } else if config.quick_trigger {
        content = content.push(caption(palette, message::mapping_trigger_preview_hint()));
    }
    content.extend([
        curve_fields(palette, config.curve, &config.curve_parameters, busy),
        controls::divider(palette).into(),
        number_fields(
            palette,
            config,
            &[
                NumberField::new(
                    TriggerConfig::INNER_DEADZONE,
                    message::mapping_start_deadzone(),
                    1.0,
                    percent,
                ),
                NumberField::new(
                    TriggerConfig::OUTER_DEADZONE,
                    message::mapping_end_range(),
                    1.0,
                    percent,
                ),
                NumberField::new(
                    TriggerConfig::ACTUATION,
                    message::mapping_actuation(),
                    1.0,
                    percent,
                ),
            ],
            Message::TriggerNumber,
            busy,
        )
        .into(),
        column![
            body(palette, message::mapping_trigger_advanced()).color(palette.text),
            toggle_row(
                palette,
                if xbox {
                    message::mapping_default_actuation()
                } else {
                    message::mapping_preserve_press()
                },
                if xbox {
                    message::mapping_native_actuation_hint()
                } else {
                    message::mapping_custom_actuation_hint()
                },
                config.actuation.is_none(),
                Message::DefaultActuation(config.actuation.is_some()),
                busy,
            ),
            toggle_row(
                palette,
                message::mapping_quick_trigger(),
                message::mapping_quick_trigger_hint(),
                config.quick_trigger,
                Message::QuickTrigger(!config.quick_trigger),
                busy,
            ),
        ]
        .spacing(12)
        .into(),
    ])
}

fn curve_selector(palette: Palette, curve: Curve, busy: bool) -> Column<'static, Message> {
    controls::field(
        palette,
        message::mapping_response_curve(),
        controls::select(
            palette,
            &CURVES,
            Some(curve),
            (!busy).then_some(|kind| Message::Curve(CurveEdit::Kind(kind))),
            ToString::to_string,
            [10, 12],
            (theme::TEXT_SIZE, theme::TEXT_LINE_HEIGHT),
        ),
    )
}

fn curve_drag(
    curve: Curve,
    [inner, outer]: [f64; 2],
    gain: f64,
    busy: bool,
) -> Option<impl Fn(usize, controls::MarkerEdit) -> Message + 'static> {
    (!busy && curve == Curve::Custom).then_some(move |id, edit| {
        Message::Curve(match edit {
            controls::MarkerEdit::Move([x, y]) => CurveEdit::Point {
                id,
                coordinates: [
                    x.map(|x| ((x - inner) / (outer - inner) * 100.0).round()),
                    y.map(|y| (y / gain * 100.0).round()),
                ],
                step: 1.0,
            },
            controls::MarkerEdit::Remove => CurveEdit::RemovePoint(id),
        })
    })
}

fn curve_fields(
    palette: Palette,
    curve: Curve,
    parameters: &CurveParameters,
    busy: bool,
) -> Element<'static, Message> {
    if curve != Curve::Custom {
        return controls::slider(
            palette,
            body(palette, message::mapping_curve_strength()),
            *CURVE_STRENGTH.start() as f32..=*CURVE_STRENGTH.end() as f32,
            parameters.strength as f32,
            0.01,
            sensitivity(parameters.strength),
            (!busy).then_some(|value| Message::Curve(CurveEdit::Strength(value))),
        );
    }

    let points = parameters.points();
    let count = controls::slider(
        palette,
        body(palette, message::mapping_curve_point_count()),
        *CURVE_POINT_COUNT.start() as f32..=*CURVE_POINT_COUNT.end() as f32,
        points.len() as f32,
        1.0,
        points.len().to_string(),
        (!busy).then_some(|value| Message::Curve(CurveEdit::PointCount(value))),
    );
    let rows = parameters
        .point_ids()
        .iter()
        .copied()
        .zip(points)
        .enumerate()
        .map(|(index, (id, &[x, y]))| {
            let point_number = index + 1;
            let coordinate = |axis: usize, name, value| {
                controls::slider(
                    palette,
                    body(palette, message::mapping_curve_point(&point_number, &name)),
                    0.0..=100.0,
                    value as f32,
                    0.01,
                    percent(value),
                    (!busy).then_some(move |value| {
                        let mut coordinates = [None; 2];
                        coordinates[axis] = Some(f64::from(value));
                        Message::Curve(CurveEdit::Point {
                            id,
                            coordinates,
                            step: 0.01,
                        })
                    }),
                )
            };
            (
                id,
                controls::parallel_sliders(
                    coordinate(0, "X", x),
                    coordinate(1, "Y", y),
                    controls::PROPERTY_PADDING,
                ),
            )
        });
    column![
        count,
        controls::reorder_column(rows, 9.0, controls::ReorderDrag::Disabled)
    ]
    .spacing(9)
    .width(Fill)
    .into()
}

fn toggle_row<Message: Clone + 'static>(
    palette: Palette,
    label: &'static str,
    description: &'static str,
    value: bool,
    message: Message,
    busy: bool,
) -> Element<'static, Message> {
    row![
        column![body(palette, label), caption(palette, description)]
            .spacing(4)
            .width(Fill),
        controls::toggle(palette, value, (!busy).then_some(message)),
    ]
    .spacing(8)
    .align_y(alignment::Vertical::Center)
    .into()
}

struct NumberField<Config> {
    parameter: NumberParameter<Config>,
    label: &'static str,
    step: f32,
    display: fn(f64) -> String,
    slider_max: f64,
}

impl<Config> NumberField<Config> {
    fn new(
        parameter: NumberParameter<Config>,
        label: &'static str,
        step: f32,
        display: fn(f64) -> String,
    ) -> Self {
        Self {
            parameter,
            label,
            step,
            display,
            slider_max: f64::from(f32::MAX),
        }
    }

    fn with_slider_max(mut self, maximum: f64) -> Self {
        self.slider_max = maximum;
        self
    }
}

fn number_fields<Config: 'static, Message: Clone + 'static>(
    palette: Palette,
    config: &Config,
    parameters: &[NumberField<Config>],
    on_change: impl Fn(NumberParameter<Config>, f32) -> Message + Copy + 'static,
    busy: bool,
) -> Column<'static, Message> {
    let mut fields = column![].spacing(9).width(Fill);
    for field in parameters {
        let parameter = field.parameter;
        let Some(value) = (parameter.value)(config) else {
            continue;
        };
        let range = (parameter.range)(config);
        let maximum = range
            .end()
            .min(field.slider_max.max(value))
            .min(f64::from(f32::MAX)) as f32;
        fields = fields.push(controls::slider(
            palette,
            body(palette, field.label),
            *range.start() as f32..=maximum,
            (value as f32).min(maximum),
            field.step,
            (field.display)(value),
            (!busy).then_some(move |value| on_change(parameter, value)),
        ));
    }
    fields
}

#[cfg(test)]
#[path = "../../../../tests/src/ui/pages/button_mapping/properties_test.rs"]
mod tests;
