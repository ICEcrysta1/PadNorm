//! 声明式插件配置表单；调用方持有草稿并处理编辑消息。

use iced_controls::Element;
use iced_controls::layout::Fill;
use iced_controls::layout::column;
use iced_controls::layout::row;
use iced_controls::select;
use iced_controls::slider;
use iced_controls::style::DEFAULT_PROPERTY_PADDING;
use iced_controls::text as control_text;
use iced_controls::toggle;
use padnorm_core::mapping::gamepad::GamepadButton;
use padnorm_core::mapping::gamepad::models::DeviceDefinition;
use padnorm_core::mapping::gamepad::models::InputCapabilities;
use padnorm_i18n::message;
use padnorm_plugin_api::ConfigControl;
use padnorm_plugin_api::ConfigField;

use crate::assets::keys::button_icon;
use crate::assets::keys::button_label;
use crate::ui::display::localized_text;
use crate::ui::theme::Palette;

pub(in crate::ui) fn view<'a, Message: Clone + 'a>(
    palette: Palette,
    title: Option<&str>,
    fields: &[ConfigField],
    default_language: Option<&str>,
    device: Option<(&'a DeviceDefinition, InputCapabilities)>,
    on_change: impl Fn(usize, ConfigControl) -> Message + Clone + 'a,
) -> Element<'a, Message> {
    let mut content = iced_controls::layout::column![].spacing(12).width(Fill);
    if let Some(title) = title {
        content = content.push(control_text::label(palette, title.to_owned()).color(palette.text));
    }
    let buttons = device
        .into_iter()
        .flat_map(|(_, capabilities)| capabilities.buttons())
        .collect::<Vec<_>>();
    let editor = |index, field: &ConfigField| -> Element<'a, Message> {
        let on_change = on_change.clone();
        let heading = column![control_text::label(
            palette,
            localized_text(&field.name, default_language).to_owned()
        )]
        .spacing(4)
        .width(Fill);
        let description = localized_text(&field.description, default_language);
        let heading = if description.is_empty() {
            heading
        } else {
            heading.push(control_text::caption(palette, description.to_owned()))
        };
        match &field.control {
            ConfigControl::Toggle { value } => row![
                heading,
                toggle::view(
                    palette,
                    *value,
                    Some(on_change(index, ConfigControl::Toggle { value: !value }))
                )
            ]
            .spacing(8)
            .align_y(iced_controls::layout::Center)
            .into(),
            ConfigControl::Slider {
                min,
                max,
                step,
                value,
                unit,
                pair_with_next,
            } => {
                let (min, max, step, value, pair_with_next) =
                    (*min, *max, *step, *value, *pair_with_next);
                let unit = unit.clone();
                slider::view(
                    palette,
                    heading,
                    min..=max,
                    value,
                    step,
                    padnorm_i18n::display::with_unit(value, &unit),
                    Some(move |value| {
                        on_change(
                            index,
                            ConfigControl::Slider {
                                min,
                                max,
                                step,
                                value,
                                unit: unit.clone(),
                                pair_with_next,
                            },
                        )
                    }),
                )
            }
            ConfigControl::Button { value } => {
                let selected = value.as_ref().and_then(|value| {
                    buttons
                        .iter()
                        .find(|button| button.control() == *value)
                        .copied()
                });
                let mut editor = column![heading].spacing(10);
                if let Some((device, _)) = device.filter(|_| !buttons.is_empty()) {
                    editor = editor.push(select::with_icon(
                        palette,
                        &buttons,
                        selected,
                        Some(move |button: GamepadButton| {
                            on_change(
                                index,
                                ConfigControl::Button {
                                    value: Some(button.control()),
                                },
                            )
                        }),
                        |button| button_label(*button, device.default_output).to_owned(),
                        move |button| {
                            iced_controls::graphics::Icon::from(button_icon(
                                button,
                                device.default_output,
                                palette.mapping_icon_foreground,
                            ))
                        },
                    ));
                } else {
                    editor = editor.push(control_text::caption(
                        palette,
                        message::plugin_config_connect_hint(),
                    ));
                }
                if device.is_some() && value.is_some() && selected.is_none() {
                    editor = editor.push(
                        control_text::caption(palette, message::plugin_config_unsupported_button())
                            .color(palette.warning_text),
                    );
                }
                editor.into()
            }
        }
    };
    let mut fields = fields.iter().enumerate();
    while let Some((index, field)) = fields.next() {
        let first = editor(index, field);
        let pair = if matches!(
            field.control,
            ConfigControl::Slider {
                pair_with_next: true,
                ..
            }
        ) {
            fields.next()
        } else {
            None
        };
        content = content.push(if let Some((index, next)) = pair {
            slider::parallel(first, editor(index, next), DEFAULT_PROPERTY_PADDING)
        } else {
            first
        });
    }
    content.into()
}
