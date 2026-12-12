//! 按键、摇杆、扳机与触摸板分区属性视图；编辑消息交给映射页面维护草稿。

use std::sync::OnceLock;

use iced_controls::Element;
use iced_controls::button;
use iced_controls::curve;
use iced_controls::graphics;
use iced_controls::layout as control_layout;
use iced_controls::layout::Column;
use iced_controls::layout::Fill;
use iced_controls::layout::alignment;
use iced_controls::layout::column;
use iced_controls::layout::container;
use iced_controls::layout::row;
use iced_controls::layout::space;
use iced_controls::segmented;
use iced_controls::select;
use iced_controls::slider;
use iced_controls::style::Border;
use iced_controls::style::DEFAULT_PROPERTY_PADDING;
use iced_controls::text::caption;
use iced_controls::text::label as body;
use iced_controls::toggle;
use padnorm_core::mapping::ButtonBinding;
use padnorm_core::mapping::Curve;
use padnorm_core::mapping::GamepadButton;
use padnorm_core::mapping::KeyboardKey;
use padnorm_core::mapping::MouseAction;
use padnorm_core::mapping::NumberParameter;
use padnorm_core::mapping::StickConfig;
use padnorm_core::mapping::SystemButton;
use padnorm_core::mapping::Target;
use padnorm_core::mapping::TouchpadAction;
use padnorm_core::mapping::TouchpadSide;
use padnorm_core::mapping::TriggerConfig;
use padnorm_core::mapping::TriggerOutput;
use padnorm_core::mapping::gamepad::Axis;
use padnorm_core::mapping::gamepad::AxisConfig;
use padnorm_core::mapping::gamepad::CURVE_POINT_COUNT;
use padnorm_core::mapping::gamepad::CURVE_STRENGTH;
use padnorm_core::mapping::gamepad::CurveParameters;
use padnorm_core::mapping::gamepad::PressSource;
use padnorm_core::mapping::gamepad::models::DeviceDefinition;
use padnorm_core::mapping::gamepad::models::InputCapabilities;
use padnorm_core::mapping::gamepad::models::OutputKind;
use padnorm_core::plugins::ButtonTarget;
use padnorm_core::plugins::Registry;
use padnorm_core::plugins::StickTarget;
use padnorm_core::plugins::TriggerTarget;
use padnorm_core::settings::profile::Layer;
use padnorm_core::settings::profile::PluginSlot;
use padnorm_i18n::display::breadcrumb;
use padnorm_i18n::display::milliseconds;
use padnorm_i18n::display::percent;
use padnorm_i18n::display::sensitivity;
use padnorm_i18n::message;
use padnorm_message::ToText;
use padnorm_plugin_api::ControlDeclaration;
use padnorm_plugin_api::ControlId;
use padnorm_plugin_api::Manifest;

use super::super::BindingEdit;
use super::super::CurveEdit;
use super::super::Message;
use super::super::Page;
use super::super::Selection;
use super::icons::target_icon;
use crate::assets::action;
use crate::assets::keys::button_icon;
use crate::assets::keys::button_label;
use crate::assets::navigation;
use crate::ui::display::localized_text;
use crate::ui::theme;
use crate::ui::theme::Palette;

const CURVES: [Curve; 4] = [Curve::Linear, Curve::EaseIn, Curve::EaseOut, Curve::Custom];
type CurveMarkers = Vec<(usize, [f64; 2])>;

fn localized_label(value: &impl ToText) -> String {
    padnorm_i18n::render(&value.to_text()).into_owned()
}

fn plugin_label(key: &ControlId, declaration: Option<(&Manifest, &ControlDeclaration)>) -> String {
    let Some((manifest, control)) = declaration else {
        return message::err_plugin_unloaded(&key.plugin, &key.id);
    };
    let default_language = manifest.default_language.as_deref();
    padnorm_i18n::display::control_title(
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
    control_layout::field(
        palette,
        message::mapping_additional_plugins(),
        select::view(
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

pub(super) struct Editor<'a> {
    device: &'static DeviceDefinition,
    output: OutputKind,
    capabilities: InputCapabilities,
    selection: Selection,
    profile: &'a Layer,
    layer: usize,
    dirty: bool,
}

impl<'a> From<&'a Page> for Editor<'a> {
    fn from(page: &'a Page) -> Self {
        Self {
            device: page.device,
            output: page.draft.output_kind(page.device),
            capabilities: page.capabilities,
            selection: page.selected,
            profile: &page.draft.layers[page.layer],
            layer: page.layer,
            dirty: page.layer_changes().contains(&page.selected),
        }
    }
}

pub(super) fn view<'a>(
    editor: Editor<'a>,
    palette: Palette,
    locked: bool,
    registry: &'a Registry,
    icons: &'a crate::ui::pages::plugin::ButtonIcons,
) -> Element<'a, Message> {
    let Editor {
        device,
        output,
        capabilities,
        selection,
        profile,
        layer,
        dirty,
    } = editor;
    let selected_binding = if let Selection::Button(button) = selection {
        #[expect(clippy::expect_used, reason = "选中的可用按钮来自当前设备的映射草稿")]
        let binding = profile
            .binding(button)
            .expect("映射草稿包含当前选中的按钮绑定");
        Some((button, binding))
    } else {
        None
    };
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
    let kind = match selected_binding.map(|(_, binding)| &binding.target) {
        Some(Target::Keyboard { .. }) => message::ui_keyboard(),
        Some(Target::Mouse { .. }) => message::ui_mouse(),
        Some(Target::System { .. }) => message::ui_system(),
        Some(Target::Plugin { .. }) => message::ui_plugin(),
        _ => kind,
    };
    let selected = control_layout::selection_summary(
        palette,
        graphics::Graphic::square(selection.icon(palette, device.default_output), 42).into(),
        selection.label(device),
        None::<&str>,
    );

    let heading = row![
        caption(palette, breadcrumb(&[message::mapping_properties(), kind])),
        space().width(Fill),
        graphics::operation_icon(navigation::SLIDERS_HORIZONTAL, 15, palette.text),
    ]
    .spacing(8)
    .align_y(alignment::Vertical::Center);
    let mut content = column![heading, selected, control_layout::divider(palette),]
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
                    matches!(
                        device.default_output,
                        OutputKind::Xbox360 | OutputKind::Switch2Pro
                    ),
                    output,
                    registry,
                ))
                .push(control_layout::divider(palette))
                .push(body(palette, message::mapping_press_mapping()).color(palette.text)),
        };
    }
    if let Some((button, binding)) = selected_binding {
        content = content.push(
            binding_fields(
                palette,
                output,
                binding.clone(),
                button.into(),
                layer,
                registry,
                icons,
            )
            .map(move |edit| Message::Binding(button.into(), edit)),
        );
    } else if let Selection::Touchpad(side) = selection {
        content = content.push(touchpad_fields(
            palette, output, side, profile, layer, registry, icons,
        ));
    }

    let mut forms = Vec::new();
    for slot in selection.plugin_slots().into_iter().flatten() {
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
            .push(control_layout::divider(palette))
            .push(body(palette, message::plugin_configuration()).color(palette.text));
        for (slot, label, target, fields) in forms {
            let default_language = registry
                .manifests()
                .iter()
                .find(|manifest| manifest.guid == target.plugin)
                .and_then(|manifest| manifest.default_language.as_deref());
            let ids: Vec<_> = fields.iter().map(|field| field.id.clone()).collect();
            content = content.push(crate::ui::pages::plugin::configuration::view(
                palette,
                titles.then_some(label),
                &fields,
                default_language,
                Some((device, capabilities)),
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
        control_layout::notice(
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
        status,
        button::view(
            palette,
            container(
                row![
                    graphics::operation_icon(action::ROTATE_CCW, 14, palette.text),
                    body(palette, reset),
                ]
                .spacing(8)
                .align_y(alignment::Vertical::Center)
            )
            .center_x(Fill),
            button::Tone::Outline,
        )
        .width(Fill)
        .height(40)
        .padding([10, 0])
        .on_press(Message::ResetSelected),
    ]
    .spacing(16)
    .width(Fill);

    control_layout::property_panel(
        palette,
        iced_controls::interaction::lock_input(locked, content),
        iced_controls::interaction::lock_input(locked, footer),
    )
}

fn touchpad_fields<'a>(
    palette: Palette,
    output: OutputKind,
    side: TouchpadSide,
    profile: &Layer,
    layer: usize,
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
        let mut behavior = column![control_layout::field(
            palette,
            label,
            segmented::view(
                palette,
                &[message::mapping_unmapped(), mapped],
                move |option| (option == mapped) == is_mapped,
                move |option| { Some(Message::TouchpadEnabled(side, action, option == mapped)) },
                segmented::Appearance::Inset,
            ),
        )]
        .spacing(9)
        .width(Fill);
        if let Some(binding) = binding {
            behavior = behavior.push(
                binding_fields(palette, output, binding, source, layer, registry, icons)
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
    segmented::view(
        palette,
        &options,
        move |kind| kind == selected,
        move |kind| match kind {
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
        },
        segmented::Appearance::Inset,
    )
    .into()
}

fn binding_fields<'a>(
    palette: Palette,
    output: OutputKind,
    binding: ButtonBinding,
    source: PressSource,
    layer: usize,
    registry: &'a Registry,
    icons: &'a crate::ui::pages::plugin::ButtonIcons,
) -> Element<'a, BindingEdit> {
    let output_buttons = output.output_buttons();
    let source_button = source.output_button();
    let default_button = if output_buttons.contains(&source_button) {
        source_button
    } else {
        GamepadButton::South
    };
    let show_labels = matches!(source, PressSource::Button(_));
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
    ));
    if system_target {
        behavior = behavior.push(toggle_row(
            palette,
            message::mapping_pass_through_shift(),
            message::mapping_pass_through_shift_hint(),
            binding.pass_through_shift,
            BindingEdit::PassThroughShift(!binding.pass_through_shift),
        ));
    }
    let output_type = output_type(
        palette,
        binding.target.clone(),
        default_button,
        layer,
        registry.button_targets().first().cloned(),
    );
    let target = match binding.target {
        Target::Gamepad { gamepad } => select::with_icon(
            palette,
            output_buttons,
            Some(gamepad),
            Some(|button: GamepadButton| BindingEdit::Target(button.into())),
            move |button| button_label(*button, output).to_owned(),
            move |button| {
                graphics::Icon::from(button_icon(button, output, palette.mapping_icon_foreground))
            },
        ),
        Target::Keyboard { keyboard } => select::with_icon(
            palette,
            KeyboardKey::ALL,
            Some(keyboard),
            Some(|keyboard| BindingEdit::Target(Target::Keyboard { keyboard })),
            localized_label,
            move |keyboard| target_icon(palette, &Target::Keyboard { keyboard }, output, icons),
        ),
        Target::Mouse { mouse } => select::with_icon(
            palette,
            MouseAction::ALL,
            Some(mouse),
            Some(|mouse| BindingEdit::Target(Target::Mouse { mouse })),
            localized_label,
            move |mouse| target_icon(palette, &Target::Mouse { mouse }, output, icons),
        ),
        Target::System { system } => select::with_icon(
            palette,
            system_targets(layer),
            Some(system),
            Some(|system| BindingEdit::Target(Target::System { system })),
            localized_label,
            move |system| target_icon(palette, &Target::System { system }, output, icons),
        ),
        Target::Plugin { plugin } => select::with_icon(
            palette,
            registry.button_targets(),
            Some(plugin),
            Some(|plugin| BindingEdit::Target(Target::Plugin { plugin })),
            move |target| plugin_label(target.key(), target.declaration(registry)),
            move |plugin| target_icon(palette, &Target::Plugin { plugin }, output, icons),
        ),
    };
    let (output_type, target) = if show_labels {
        (
            control_layout::field(palette, message::mapping_type(), output_type).into(),
            control_layout::field(palette, message::mapping_mapped_to(), target).into(),
        )
    } else {
        (output_type, target)
    };
    column![
        column![output_type, target]
            .spacing(if show_labels { 14 } else { 9 })
            .width(Fill),
        control_layout::divider(palette),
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
    registry: &'a Registry,
) -> Column<'a, Message> {
    let boundaries = [config.inner_deadzone / 100.0, config.outer_deadzone / 100.0];
    let (points, markers) = if config.curve == Curve::Custom {
        curve_preview(
            &config.curve_parameters,
            boundaries,
            config.sensitivity,
            |strength| config.response_at(strength),
        )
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
                radius: palette.radii.control.into(),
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
            Some(Message::StickPlugin),
        ),
        control_layout::field(palette, message::mapping_output_mode(), fixed_output),
        curve_selector(palette, config.curve),
        curve::preview(
            palette,
            curve_labels(),
            points,
            markers,
            Vec::new(),
            boundaries,
            curve_drag(config.curve, boundaries, config.sensitivity),
        ),
        curve_fields(palette, config.curve, &config.curve_parameters),
        control_layout::divider(palette),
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
        ),
        column![
            body(palette, message::mapping_stick_advanced()).color(palette.text),
            toggle_row(
                palette,
                message::mapping_invert_y(),
                message::mapping_invert_y_hint(),
                config.invert_y,
                Message::InvertY(!config.invert_y),
            ),
            toggle_row(
                palette,
                message::mapping_circular(),
                message::mapping_circular_hint(),
                config.circular,
                Message::Circular(!config.circular),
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
    has_native_threshold: bool,
    output: OutputKind,
    registry: &'a Registry,
) -> Column<'a, Message> {
    // 仅在预览中使用设备能表示的扳机模式，切换回模拟设备时保留原配置。
    let digital_only = output == OutputKind::Switch2Pro;
    let digital_config;
    let config = if digital_only && config.output_mode != TriggerOutput::Digital {
        digital_config = TriggerConfig {
            output_mode: TriggerOutput::Digital,
            ..config.clone()
        };
        &digital_config
    } else {
        config
    };
    let native_threshold = has_native_threshold
        .then_some(padnorm_core::mapping::gamepad::models::XBOX_TRIGGER_THRESHOLD);
    let boundaries = [config.inner_deadzone / 100.0, config.outer_deadzone / 100.0];
    let (points, markers, digital, output_unknown) = if config.curve == Curve::Custom {
        let (points, markers) =
            curve_preview(&config.curve_parameters, boundaries, 1.0, |strength| {
                config.response_at(strength)
            });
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
            Some(Message::TriggerPlugin),
        ),
        control_layout::field(
            palette,
            message::mapping_output_mode(),
            select::view(
                palette,
                &TRIGGER_OUTPUTS,
                Some(config.output_mode),
                (!digital_only).then_some(Message::TriggerOutput),
                localized_label,
                [10, 12],
                (theme::TEXT_SIZE, theme::TEXT_LINE_HEIGHT),
            ),
        ),
        curve_selector(palette, config.curve),
        curve::preview(
            palette,
            curve_labels(),
            points,
            markers,
            digital,
            boundaries,
            curve_drag(config.curve, boundaries, 1.0),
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
        curve_fields(palette, config.curve, &config.curve_parameters),
        control_layout::divider(palette).into(),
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
        )
        .into(),
        column![
            body(palette, message::mapping_trigger_advanced()).color(palette.text),
            toggle_row(
                palette,
                if has_native_threshold {
                    message::mapping_default_actuation()
                } else {
                    message::mapping_preserve_press()
                },
                if has_native_threshold {
                    message::mapping_native_actuation_hint()
                } else {
                    message::mapping_custom_actuation_hint()
                },
                config.actuation.is_none(),
                Message::DefaultActuation(config.actuation.is_some()),
            ),
            toggle_row(
                palette,
                message::mapping_quick_trigger(),
                message::mapping_quick_trigger_hint(),
                config.quick_trigger,
                Message::QuickTrigger(!config.quick_trigger),
            ),
        ]
        .spacing(12)
        .into(),
    ])
}

fn curve_selector(palette: Palette, curve: Curve) -> Column<'static, Message> {
    control_layout::field(
        palette,
        message::mapping_response_curve(),
        select::view(
            palette,
            &CURVES,
            Some(curve),
            Some(|kind| Message::Curve(CurveEdit::Kind(kind))),
            localized_label,
            [10, 12],
            (theme::TEXT_SIZE, theme::TEXT_LINE_HEIGHT),
        ),
    )
}

/// 按经过死区和增益的坐标采样，并把每个控制点精确放在曲线上。
fn curve_preview(
    parameters: &CurveParameters,
    [inner, outer]: [f64; 2],
    gain: f64,
    evaluate: impl Fn(f64) -> f64,
) -> (Vec<[f64; 2]>, CurveMarkers) {
    let position = |x| inner + (outer - inner) * (x / 100.0);
    let project = |[x, y]: [f64; 2]| [position(x), (y / 100.0 * gain).min(1.0)];
    let sample = |x| [x, evaluate(x)];
    let markers = parameters
        .point_ids()
        .iter()
        .copied()
        .zip(parameters.points().iter().copied().map(project))
        .collect();
    let segment_ends = parameters
        .points()
        .iter()
        .map(|[x, _]| *x)
        .filter(|&x| x > 0.0 && x < 100.0)
        .chain(std::iter::once(100.0));
    let mut samples = vec![sample(0.0), sample(inner)];
    let mut left = 0.0;
    for right in segment_ends {
        let span = right - left;
        // 短区间也保留足够的采样，避免相邻控制点靠近时丢掉弯曲细节。
        let steps = (span * 2.55).ceil().max(32.0) as u32;
        for step in 0..steps {
            let t = f64::from(step) / f64::from(steps);
            samples.push(sample(position(left + span * t)));
        }
        left = right;
    }
    samples.extend([sample(outer), sample(1.0)]);
    (samples, markers)
}

fn curve_drag(
    curve: Curve,
    [inner, outer]: [f64; 2],
    gain: f64,
) -> Option<impl Fn(usize, curve::MarkerEdit) -> Message + 'static> {
    (curve == Curve::Custom).then_some(move |id, edit| {
        Message::Curve(match edit {
            curve::MarkerEdit::Move([x, y]) => CurveEdit::Point {
                id,
                coordinates: [
                    x.map(|x| ((x - inner) / (outer - inner) * 100.0).round()),
                    y.map(|y| (y / gain * 100.0).round()),
                ],
                step: 1.0,
            },
            curve::MarkerEdit::Remove => CurveEdit::RemovePoint(id),
        })
    })
}

fn curve_fields(
    palette: Palette,
    curve: Curve,
    parameters: &CurveParameters,
) -> Element<'static, Message> {
    if curve != Curve::Custom {
        return slider::view(
            palette,
            body(palette, message::mapping_curve_strength()),
            *CURVE_STRENGTH.start() as f32..=*CURVE_STRENGTH.end() as f32,
            parameters.strength as f32,
            0.01,
            sensitivity(parameters.strength),
            Some(|value| Message::Curve(CurveEdit::Strength(value))),
        );
    }

    let points = parameters.points();
    let count = slider::view(
        palette,
        body(palette, message::mapping_curve_point_count()),
        *CURVE_POINT_COUNT.start() as f32..=*CURVE_POINT_COUNT.end() as f32,
        points.len() as f32,
        1.0,
        points.len().to_string(),
        Some(|value| Message::Curve(CurveEdit::PointCount(value))),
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
                slider::view(
                    palette,
                    body(palette, message::mapping_curve_point(&point_number, &name)),
                    0.0..=100.0,
                    value as f32,
                    0.01,
                    percent(value),
                    Some(move |value| {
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
                slider::parallel(
                    coordinate(0, "X", x),
                    coordinate(1, "Y", y),
                    DEFAULT_PROPERTY_PADDING,
                ),
            )
        });
    column![
        count,
        iced_controls::reorder::reorder_column(
            rows,
            9.0,
            iced_controls::reorder::ReorderDrag::Disabled
        )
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
) -> Element<'static, Message> {
    row![
        column![body(palette, label), caption(palette, description)]
            .spacing(4)
            .width(Fill),
        toggle::view(palette, value, Some(message)),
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
        fields = fields.push(slider::view(
            palette,
            body(palette, field.label),
            *range.start() as f32..=maximum,
            (value as f32).min(maximum),
            field.step,
            (field.display)(value),
            Some(move |value| on_change(parameter, value)),
        ));
    }
    fields
}

#[cfg(test)]
#[path = "../../../../../tests/src/ui/pages/mapping/view/properties_test.rs"]
mod tests;

fn curve_labels() -> [std::borrow::Cow<'static, str>; 4] {
    let (minimum, maximum, output_maximum) = padnorm_i18n::display::PERCENT_SCALE_LABELS;
    [
        message::mapping_curve_output().into(),
        minimum.into(),
        maximum.into(),
        output_maximum.into(),
    ]
}
