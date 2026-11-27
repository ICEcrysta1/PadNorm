//! 声明式插件配置表单；调用方持有草稿并处理编辑消息。

use crate::i18n::button_label;
use crate::i18n::localized_text;
use crate::i18n::message;
use crate::mapping::gamepad::GamepadButton;
use crate::mapping::gamepad::device::models::DeviceDefinition;
use crate::ui::controls;
use crate::ui::theme::Palette;
use iced::Element;
use iced::Fill;
use iced::widget::column;
use iced::widget::row;
use padnorm_plugin_api::ConfigControl;
use padnorm_plugin_api::ConfigField;

use super::super::button_mapping::selection::button_icon;
use crate::mapping::gamepad::device::models::InputCapabilities;

pub(in crate::ui) fn view<'a, Message: Clone + 'a>(
    palette: Palette,
    title: Option<&str>,
    fields: &[ConfigField],
    default_language: Option<&str>,
    device: Option<(&'a DeviceDefinition, InputCapabilities)>,
    busy: bool,
    on_change: impl Fn(usize, ConfigControl) -> Message + Clone + 'a,
) -> Element<'a, Message> {
    let mut content = iced::widget::Column::new().spacing(12).width(Fill);
    if let Some(title) = title {
        content = content.push(controls::label(palette, title.to_owned()).color(palette.text));
    }
    let buttons = device
        .into_iter()
        .flat_map(|(_, capabilities)| capabilities.buttons())
        .collect::<Vec<_>>();
    let editor = |index, field: &ConfigField| -> Element<'a, Message> {
        let on_change = on_change.clone();
        let heading = column![controls::label(
            palette,
            localized_text(&field.name, default_language).to_owned()
        )]
        .spacing(4)
        .width(Fill);
        let description = localized_text(&field.description, default_language);
        let heading = if description.is_empty() {
            heading
        } else {
            heading.push(controls::caption(palette, description.to_owned()))
        };
        match &field.control {
            ConfigControl::Toggle { value } => row![
                heading,
                controls::toggle(
                    palette,
                    *value,
                    (!busy).then(|| on_change(index, ConfigControl::Toggle { value: !value }))
                )
            ]
            .spacing(8)
            .align_y(iced::Center)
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
                controls::slider(
                    palette,
                    heading,
                    min..=max,
                    value,
                    step,
                    crate::i18n::display::with_unit(value, &unit),
                    (!busy).then_some(move |value| {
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
                if let Some((device, _)) = device.filter(|_| !busy && !buttons.is_empty()) {
                    editor = editor.push(controls::icon_select(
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
                        |button| button_label(*button, device).to_owned(),
                        move |button| controls::Icon::Svg(button_icon(palette, button, device)),
                    ));
                } else {
                    editor = editor.push(controls::caption(
                        palette,
                        if device.is_none() {
                            message::plugin_config_connect_hint()
                        } else {
                            message::ui_saving()
                        },
                    ));
                }
                if device.is_some() && value.is_some() && selected.is_none() {
                    editor = editor.push(
                        controls::caption(palette, message::plugin_config_unsupported_button())
                            .color(palette.warning),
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
            controls::parallel_sliders(first, editor(index, next), controls::PROPERTY_PADDING)
        } else {
            first
        });
    }
    content.into()
}
