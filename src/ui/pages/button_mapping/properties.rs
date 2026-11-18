//! 按键、摇杆、扳机与触摸板分区属性视图；编辑消息交给映射页面维护草稿。

use std::sync::OnceLock;

use iced::widget::{Column, Space, column, container, row, svg};
use iced::{Border, Element, Fill, alignment};

use crate::mapping::{
    ButtonBinding, Curve, GamepadButton, Layer, NumberParameter, StickConfig, Target,
    TriggerConfig, TriggerOutput,
    axes::percent,
    dualsense::{Button as DualSenseButton, TouchpadAction, TouchpadSide},
    keyboard::Key as KeyboardKey,
    mouse::Action as MouseAction,
    system::Button as SystemButton,
    xbox::Button as XboxButton,
};
use crate::ui::{controls, theme};
use controls::{caption, label as body};

use super::selection::{Selection, button_icon, target_icon};
use super::{BindingEdit, Message};

const CURVES: [Curve; 3] = [Curve::Linear, Curve::EaseIn, Curve::EaseOut];

#[derive(Clone, Copy, PartialEq)]
struct PluginChoice<T>(Option<T>);

impl<T: std::fmt::Display> std::fmt::Display for PluginChoice<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.0 {
            Some(target) => target.fmt(formatter),
            None => formatter.write_str(i18n!(no_plugin)),
        }
    }
}
const TRIGGER_OUTPUTS: [TriggerOutput; 2] = [TriggerOutput::Analog, TriggerOutput::Digital];

pub(super) fn view<'a>(
    device: &'static crate::devices::gamepad::DeviceDefinition,
    selection: Selection,
    profile: &'a Layer,
    layer: usize,
    dirty: bool,
    busy: bool,
) -> Element<'a, Message> {
    let (kind, reset) = match selection {
        Selection::LeftStick | Selection::RightStick => (i18n!(stick), i18n!(reset_stick)),
        Selection::Button(button) if button.trigger_index().is_some() => {
            (i18n!(trigger), i18n!(reset_trigger))
        }
        Selection::Button(_) => (i18n!(gamepad), i18n!(reset_button)),
        Selection::Touchpad(_) => (i18n!(touchpad), i18n!(reset_region)),
    };
    let kind = match selection {
        Selection::Button(button) => match profile.binding(button).unwrap().target {
            Target::Keyboard { .. } => i18n!(keyboard),
            Target::Mouse { .. } => i18n!(mouse),
            Target::System { .. } => i18n!(system),
            Target::Plugin { .. } => i18n!(plugin),
            _ => kind,
        },
        _ => kind,
    };
    let selected = controls::selection_summary(
        svg(selection.icon(device))
            .width(42)
            .height(42)
            .content_fit(iced::ContentFit::Contain)
            .into(),
        selection.label(),
        selection.detail(),
    );

    static SLIDERS: OnceLock<svg::Handle> = OnceLock::new();
    let heading = row![
        body(i18n!(mapping_properties, kind = kind)).color(theme::text_bright()),
        Space::new().width(Fill),
        svg(SLIDERS
            .get_or_init(|| svg::Handle::from_memory(include_bytes!(
                "../../assets/sliders-horizontal.svg"
            )))
            .clone())
        .width(15)
        .height(15)
        .style(|_, _| svg::Style {
            color: Some(theme::text())
        }),
    ]
    .spacing(8)
    .align_y(alignment::Vertical::Center);
    let mut content = column![heading, selected, controls::divider(),]
        .spacing(14)
        .width(Fill);
    content = match selection {
        Selection::LeftStick => content.push(stick_fields(
            profile.left_stick(),
            profile.right_stick().plugin,
            true,
            busy,
        )),
        Selection::RightStick => content.push(stick_fields(
            profile.right_stick(),
            profile.left_stick().plugin,
            false,
            busy,
        )),
        Selection::Touchpad(side) => {
            content.push(touchpad_fields(device, side, profile, layer, busy))
        }
        Selection::Button(button) if button.trigger_index().is_some() => {
            let (trigger, other) = if button.trigger_index() == Some(0) {
                (profile.left_trigger(), profile.right_trigger())
            } else {
                (profile.right_trigger(), profile.left_trigger())
            };
            content
                .push(trigger_fields(
                    trigger,
                    other.plugin,
                    busy,
                    device.is_xbox(),
                ))
                .push(controls::divider())
                .push(body(i18n!(press_mapping)).color(theme::text()))
                .push(
                    binding_fields(
                        device,
                        *profile.binding(button).unwrap(),
                        button,
                        layer,
                        busy,
                        true,
                    )
                    .map(Message::Binding),
                )
        }
        Selection::Button(button) => content.push(
            binding_fields(
                device,
                *profile.binding(button).unwrap(),
                button,
                layer,
                busy,
                true,
            )
            .map(Message::Binding),
        ),
    };

    if let Ok(registry) = crate::plugins::registry() {
        let mut forms = Vec::new();
        for (slot, label) in super::plugin_slots(selection).into_iter().flatten() {
            let Some(target) = profile.plugin_target(slot, &registry) else {
                continue;
            };
            let fields: Vec<_> = profile.plugin_fields(slot, &target, &registry).collect();
            if !fields.is_empty() {
                forms.push((slot, label, target, fields));
            }
        }
        if !forms.is_empty() {
            let titles = forms.len() > 1;
            content = content
                .push(controls::divider())
                .push(body(i18n!(plugin_configuration)).color(theme::text()));
            for (slot, label, target, fields) in forms {
                let default_language = registry
                    .manifests()
                    .iter()
                    .find(|manifest| manifest.guid == target.plugin)
                    .and_then(|manifest| manifest.default_language.as_deref());
                let ids: Vec<_> = fields.iter().map(|field| field.id.clone()).collect();
                content = content.push(super::super::plugin::configuration::view(
                    titles.then_some(label),
                    &fields,
                    default_language,
                    Some(device),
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
    }

    let status: Element<'_, Message> = if dirty {
        controls::notice(
            if matches!(selection, Selection::Touchpad(_)) {
                i18n!(region_dirty)
            } else {
                i18n!(property_dirty)
            },
            i18n!(apply_hint),
        )
        .into()
    } else {
        column![
            caption(i18n!(settings_saved)).color(theme::success_text()),
            caption(i18n!(edit_apply_hint)),
        ]
        .spacing(5)
        .into()
    };
    let footer = column![
        if busy {
            column![
                caption(i18n!(processing_profile)),
                caption(i18n!(please_wait))
            ]
            .spacing(5)
            .into()
        } else {
            status
        },
        controls::button(
            container(
                row![
                    super::undo_icon()
                        .width(14)
                        .height(14)
                        .style(|_, _| svg::Style {
                            color: Some(theme::text())
                        })
                        .opacity(if busy { 0.5_f32 } else { 1.0_f32 }),
                    body(reset),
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

    controls::property_panel(content, footer)
}

fn touchpad_fields(
    device: &'static crate::devices::gamepad::DeviceDefinition,
    side: TouchpadSide,
    profile: &Layer,
    layer: usize,
    busy: bool,
) -> Column<'static, Message> {
    let region = profile.touchpad().unwrap().region(side);
    let mapped = i18n!(mapped);
    let mut content = Column::new().spacing(14).width(Fill);
    for (action, label, binding) in [
        (TouchpadAction::Touch, i18n!(touch), region.touch),
        (TouchpadAction::Press, i18n!(press), region.press),
    ] {
        let mut behavior = column![controls::field(
            label,
            controls::segmented(
                &[i18n!(unmapped), mapped],
                move |option| (option == mapped) == binding.is_some(),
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
                    device,
                    binding,
                    DualSenseButton::TouchpadClick.into(),
                    layer,
                    busy,
                    false,
                )
                .map(move |edit| Message::TouchpadBinding(side, action, edit)),
            );
        }
        content = content.push(behavior);
    }
    content
}

fn output_type(
    target: Target,
    default_button: GamepadButton,
    layer: usize,
    busy: bool,
) -> Element<'static, BindingEdit> {
    let options = [
        i18n!(mapping_type_gamepad),
        i18n!(mapping_type_keyboard),
        i18n!(mouse),
        i18n!(system),
        i18n!(mapping_type_plugin),
    ];
    let [gamepad, keyboard, mouse, system, plugin] = options;
    controls::segmented(
        &options,
        move |kind| match target {
            Target::DualSense { .. } | Target::Xbox { .. } => kind == gamepad,
            Target::Keyboard { .. } => kind == keyboard,
            Target::Mouse { .. } => kind == mouse,
            Target::System { .. } => kind == system,
            Target::Plugin { .. } => kind == plugin,
        },
        move |kind| {
            if busy {
                return None;
            }
            match kind {
                kind if kind == gamepad => Some(BindingEdit::Target(match target {
                    Target::DualSense { .. } | Target::Xbox { .. } => target,
                    _ => default_button.into(),
                })),
                kind if kind == keyboard => Some(BindingEdit::Target(match target {
                    Target::Keyboard { .. } => target,
                    _ => Target::Keyboard {
                        keyboard: KeyboardKey::W,
                    },
                })),
                kind if kind == mouse => Some(BindingEdit::Target(match target {
                    Target::Mouse { .. } => target,
                    _ => Target::Mouse {
                        mouse: MouseAction::Left,
                    },
                })),
                kind if kind == system => Some(BindingEdit::Target(match target {
                    Target::System { .. } => target,
                    _ => Target::System {
                        system: system_targets(layer)[0],
                    },
                })),
                kind if kind == plugin => match target {
                    Target::Plugin { .. } => Some(BindingEdit::Target(target)),
                    _ => crate::plugins::registry()
                        .expect("启动时已校验插件声明")
                        .button_targets()
                        .first()
                        .copied()
                        .map(|plugin| BindingEdit::Target(Target::Plugin { plugin })),
                },
                _ => None,
            }
        },
        controls::SegmentedAppearance::Inset,
    )
    .into()
}

fn binding_fields(
    device: &'static crate::devices::gamepad::DeviceDefinition,
    binding: ButtonBinding,
    default_button: GamepadButton,
    layer: usize,
    busy: bool,
    show_labels: bool,
) -> Element<'static, BindingEdit> {
    let system_target = matches!(binding.target, Target::System { .. });
    let mut behavior = column![body(i18n!(behavior)).color(theme::text())].spacing(12);
    if !system_target {
        behavior = behavior.push(toggle_row(
            i18n!(turbo),
            i18n!(turbo_hint),
            binding.turbo,
            BindingEdit::Turbo(!binding.turbo),
            busy,
        ));
    }
    if binding.turbo && !system_target {
        behavior = behavior.push(
            number_fields(
                &binding,
                &ButtonBinding::TURBO_PARAMETERS,
                BindingEdit::Number,
                busy,
            )
            .spacing(12),
        );
    }
    behavior = behavior.push(toggle_row(
        i18n!(toggle_mode),
        if system_target {
            i18n!(shift_toggle_hint)
        } else {
            i18n!(toggle_hint)
        },
        binding.toggle,
        BindingEdit::Toggle(!binding.toggle),
        busy,
    ));
    if system_target {
        behavior = behavior.push(toggle_row(
            i18n!(pass_through_shift),
            i18n!(pass_through_shift_hint),
            binding.pass_through_shift,
            BindingEdit::PassThroughShift(!binding.pass_through_shift),
            busy,
        ));
    }
    let target = match binding.target {
        Target::DualSense { dualsense } => controls::icon_select(
            if busy { &[] } else { device.buttons },
            Some(dualsense.into()),
            |button: GamepadButton| BindingEdit::Target(button.into()),
            |button| button_icon(button).into(),
        ),
        Target::Xbox { xbox } => controls::icon_select(
            if busy { &[] } else { device.buttons },
            Some(xbox.into()),
            |button: GamepadButton| BindingEdit::Target(button.into()),
            |button| button_icon(button).into(),
        ),
        Target::Keyboard { keyboard } => controls::icon_select(
            if busy { &[] } else { KeyboardKey::ALL },
            Some(keyboard),
            |keyboard| BindingEdit::Target(Target::Keyboard { keyboard }),
            |keyboard| target_icon(Target::Keyboard { keyboard }),
        ),
        Target::Mouse { mouse } => controls::icon_select(
            if busy { &[] } else { MouseAction::ALL },
            Some(mouse),
            |mouse| BindingEdit::Target(Target::Mouse { mouse }),
            |mouse| target_icon(Target::Mouse { mouse }),
        ),
        Target::System { system } => controls::icon_select(
            if busy { &[] } else { system_targets(layer) },
            Some(system),
            |system| BindingEdit::Target(Target::System { system }),
            |system| target_icon(Target::System { system }),
        ),
        Target::Plugin { plugin } => controls::icon_select(
            if busy {
                Vec::new()
            } else {
                crate::plugins::registry()
                    .expect("启动时已校验插件声明")
                    .button_targets()
                    .to_vec()
            }
            .as_slice(),
            Some(plugin),
            |plugin| BindingEdit::Target(Target::Plugin { plugin }),
            |plugin| target_icon(Target::Plugin { plugin }),
        ),
    };
    let output_type = output_type(binding.target, default_button, layer, busy);
    let (output_type, target) = if show_labels {
        (
            controls::field(i18n!(mapping_type), output_type).into(),
            controls::field(i18n!(mapped_to), target).into(),
        )
    } else {
        (output_type, target)
    };
    column![
        column![output_type, target]
            .spacing(if show_labels { 14 } else { 9 })
            .width(Fill),
        controls::divider(),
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

fn stick_fields(
    config: &StickConfig,
    other: Option<crate::plugins::StickTarget>,
    left: bool,
    busy: bool,
) -> Column<'static, Message> {
    let plugins: Vec<_> = std::iter::once(PluginChoice(None))
        .chain(
            crate::plugins::registry()
                .expect("已加载注册表")
                .sticks()
                .iter()
                .filter(|&&target| Some(target) != other)
                .map(|&target| PluginChoice(Some(target))),
        )
        .collect();
    let points = config.response_curve();
    let output = if left {
        i18n!(left_stick)
    } else {
        i18n!(right_stick)
    };
    let fixed_output = container(body(output))
        .width(Fill)
        .height(40)
        .padding([10, 12])
        .style(|_| container::Style {
            background: Some(theme::background().into()),
            border: Border {
                color: theme::control_outline(),
                width: 1.0,
                radius: 6.0.into(),
            },
            ..container::Style::default()
        });
    column![
        controls::field(
            i18n!(additional_plugins),
            controls::select(
                &plugins,
                Some(PluginChoice(config.plugin)),
                (!busy).then_some(|choice: PluginChoice<crate::plugins::StickTarget>| {
                    Message::StickPlugin(choice.0)
                }),
                [10, 12],
                (theme::TEXT_SIZE, theme::TEXT_LINE_HEIGHT)
            )
        ),
        controls::field(i18n!(output_mode), fixed_output),
        controls::field(
            i18n!(response_curve),
            controls::select(
                &CURVES,
                Some(config.curve),
                (!busy).then_some(Message::Curve),
                [10, 12],
                (theme::TEXT_SIZE, theme::TEXT_LINE_HEIGHT)
            ),
        ),
        controls::curve_preview(
            &points,
            [config.inner_deadzone / 100.0, config.outer_deadzone / 100.0],
            [
                i18n!(inner_deadzone_legend, percent(config.inner_deadzone)),
                i18n!(outer_deadzone_legend, percent(config.outer_deadzone)),
            ],
        ),
        controls::divider(),
        number_fields(
            config,
            &StickConfig::NUMBER_PARAMETERS,
            Message::StickNumber,
            busy,
        ),
        column![
            body(i18n!(stick_advanced)).color(theme::text()),
            toggle_row(
                i18n!(invert_y),
                i18n!(invert_y_hint),
                config.invert_y,
                Message::InvertY(!config.invert_y),
                busy,
            ),
            toggle_row(
                i18n!(circular),
                i18n!(circular_hint),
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

fn trigger_fields(
    config: &TriggerConfig,
    other: Option<crate::plugins::TriggerTarget>,
    busy: bool,
    xbox: bool,
) -> Column<'static, Message> {
    let plugins: Vec<_> = std::iter::once(PluginChoice(None))
        .chain(
            crate::plugins::registry()
                .expect("已加载注册表")
                .triggers()
                .iter()
                .filter(|&&target| Some(target) != other)
                .map(|&target| PluginChoice(Some(target))),
        )
        .collect();
    let points = config.response_curve(xbox.then_some(XboxButton::TRIGGER_THRESHOLD));
    let mut content = column![
        controls::field(
            i18n!(additional_plugins),
            controls::select(
                &plugins,
                Some(PluginChoice(config.plugin)),
                (!busy).then_some(|choice: PluginChoice<crate::plugins::TriggerTarget>| {
                    Message::TriggerPlugin(choice.0)
                }),
                [10, 12],
                (theme::TEXT_SIZE, theme::TEXT_LINE_HEIGHT)
            )
        ),
        controls::field(
            i18n!(output_mode),
            controls::select(
                &TRIGGER_OUTPUTS,
                Some(config.output_mode),
                (!busy).then_some(Message::TriggerOutput),
                [10, 12],
                (theme::TEXT_SIZE, theme::TEXT_LINE_HEIGHT),
            ),
        ),
        controls::field(
            i18n!(response_curve),
            controls::select(
                &CURVES,
                Some(config.curve),
                (!busy).then_some(Message::Curve),
                [10, 12],
                (theme::TEXT_SIZE, theme::TEXT_LINE_HEIGHT)
            ),
        ),
        controls::curve_preview(
            points.as_deref().unwrap_or(&[]),
            [config.inner_deadzone / 100.0, config.outer_deadzone / 100.0],
            [
                i18n!(start_legend, percent(config.inner_deadzone)),
                i18n!(end_legend, percent(config.outer_deadzone)),
            ],
        ),
    ]
    .spacing(14)
    .width(Fill);
    if points.is_none() {
        content = content.push(caption(i18n!(digital_trigger_hint)));
    } else if config.quick_trigger {
        content = content.push(caption(i18n!(trigger_preview_hint)));
    }
    content.extend([
        controls::divider().into(),
        number_fields(
            config,
            &TriggerConfig::NUMBER_PARAMETERS,
            Message::TriggerNumber,
            busy,
        )
        .into(),
        column![
            body(i18n!(trigger_advanced)).color(theme::text()),
            toggle_row(
                if xbox {
                    i18n!(default_actuation)
                } else {
                    i18n!(preserve_press)
                },
                if xbox {
                    i18n!(native_actuation_hint)
                } else {
                    i18n!(custom_actuation_hint)
                },
                config.actuation.is_none(),
                Message::DefaultActuation(config.actuation.is_some()),
                busy,
            ),
            toggle_row(
                i18n!(quick_trigger),
                i18n!(quick_trigger_hint),
                config.quick_trigger,
                Message::QuickTrigger(!config.quick_trigger),
                busy,
            ),
        ]
        .spacing(12)
        .into(),
    ])
}

fn toggle_row<Message: Clone + 'static>(
    label: &'static str,
    description: &'static str,
    value: bool,
    message: Message,
    busy: bool,
) -> Element<'static, Message> {
    row![
        column![body(label), caption(description)]
            .spacing(4)
            .width(Fill),
        controls::toggle(value, (!busy).then_some(message)),
    ]
    .spacing(8)
    .align_y(alignment::Vertical::Center)
    .into()
}

fn number_fields<Config: Copy + 'static, Message: Clone + 'static>(
    config: &Config,
    parameters: &[NumberParameter<Config>],
    on_change: impl Fn(NumberParameter<Config>, f32) -> Message + Copy + 'static,
    busy: bool,
) -> Column<'static, Message> {
    let mut fields = column![].spacing(9).width(Fill);
    for parameter in parameters.iter().copied() {
        let Some(value) = (parameter.value)(config) else {
            continue;
        };
        let range = (parameter.range)(config);
        fields = fields.push(
            column![
                controls::labeled_row(
                    (parameter.label)(),
                    body((parameter.display)(value)).color(theme::blue_text()),
                ),
                controls::slider(
                    *range.start() as f32..=*range.end() as f32,
                    value as f32,
                    parameter.step,
                    (!busy).then_some(move |value| on_change(parameter, value)),
                ),
            ]
            .spacing(5)
            .width(Fill),
        );
    }
    fields
}
