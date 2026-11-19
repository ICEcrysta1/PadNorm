//! 声明式插件配置表单；调用方持有草稿并处理编辑消息。

use crate::{
    mapping::gamepad::device::models::DeviceDefinition,
    plugins::localized_text,
    ui::{controls, theme},
};
use iced::widget::{column, row};
use iced::{Element, Fill};
use padnorm_plugin_api::{ConfigControl, ConfigField};

use super::super::button_mapping::selection::{button_icon, button_label};

pub(in crate::ui) fn view<'a, Message: Clone + 'a>(
    title: Option<&str>,
    fields: &[ConfigField],
    default_language: Option<&str>,
    device: Option<&'a DeviceDefinition>,
    busy: bool,
    on_change: impl Fn(usize, ConfigControl) -> Message + Clone + 'a,
) -> Element<'a, Message> {
    let mut content = iced::widget::Column::new().spacing(12).width(Fill);
    if let Some(title) = title {
        content = content.push(controls::label(title.to_owned()).color(theme::text()));
    }
    let buttons = device.map_or(&[][..], |device| device.input_buttons);
    for (index, field) in fields.iter().enumerate() {
        let on_change = on_change.clone();
        let heading = column![controls::label(
            localized_text(&field.name, default_language).to_owned()
        )]
        .spacing(4)
        .width(Fill);
        let description = localized_text(&field.description, default_language);
        let heading = if description.is_empty() {
            heading
        } else {
            heading.push(controls::caption(description.to_owned()))
        };
        let editor: Element<'a, Message> = match &field.control {
            ConfigControl::Toggle { value } => row![
                heading,
                controls::toggle(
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
            } => {
                let (min, max, step, value, unit) = (*min, *max, *step, *value, unit.clone());
                column![
                    row![
                        heading,
                        controls::label(format!("{value}{}", unit)).color(theme::blue_text())
                    ]
                    .spacing(8)
                    .align_y(iced::Center),
                    controls::slider(
                        min..=max,
                        value,
                        step,
                        (!busy).then_some(move |value| on_change(
                            index,
                            ConfigControl::Slider {
                                min,
                                max,
                                step,
                                value,
                                unit: unit.clone()
                            }
                        ))
                    )
                ]
                .spacing(10)
                .into()
            }
            ConfigControl::Button { value } => {
                let selected = value.as_ref().and_then(|value| {
                    buttons
                        .iter()
                        .find(|button| button.control() == *value)
                        .copied()
                });
                let mut editor = column![heading].spacing(10);
                if let Some(device) = device.filter(|_| !busy && !buttons.is_empty()) {
                    editor = editor.push(controls::icon_select(
                        buttons,
                        selected,
                        move |button| {
                            on_change(
                                index,
                                ConfigControl::Button {
                                    value: Some(button.control()),
                                },
                            )
                        },
                        |button| button_label(*button, device).to_owned(),
                        move |button| controls::Icon::Svg(button_icon(button, device)),
                    ));
                } else {
                    editor = editor.push(controls::caption(if device.is_none() {
                        i18n!(plugin_config_connect_hint)
                    } else {
                        i18n!(ui_saving)
                    }));
                }
                if device.is_some() && value.is_some() && selected.is_none() {
                    editor = editor.push(
                        controls::caption(i18n!(plugin_config_unsupported_button))
                            .color(theme::warning()),
                    );
                }
                editor.into()
            }
        };
        content = content.push(editor);
    }
    content.into()
}
