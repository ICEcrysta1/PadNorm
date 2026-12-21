//! 插件、设置和映射页共用的插件文案与配置表单。调用方持有草稿并处理编辑消息。

use std::borrow::Cow;

use iced_controls::Element;
use iced_controls::layout::Fill;
use iced_controls::layout::column;
use iced_controls::layout::row;
use iced_controls::select;
use iced_controls::slider;
use iced_controls::text as control_text;
use iced_controls::toggle;
use padnorm_core::mapping::gamepad::PressSource;
use padnorm_core::mapping::gamepad::models::DeviceDefinition;
use padnorm_core::mapping::gamepad::models::InputCapabilities;
use padnorm_core::plugins::PluginEntry;
use padnorm_i18n::message;
use padnorm_message::Language;
use padnorm_plugin_api::ConfigControl;
use padnorm_plugin_api::ConfigField;
use padnorm_plugin_api::LocalizedText;

use crate::assets::action;
use crate::assets::keys::button_label;
use crate::assets::keys::recolor_icon;
use crate::assets::keys::touchpad_action_label;
use crate::assets::keys::touchpad_label;
use crate::assets::keys::visuals;
use crate::ui::app::theme::Palette;
use crate::ui::app::theme::SECTION_SPACING;

pub(in crate::ui) fn localized_text<'a>(
    text: &'a LocalizedText,
    default_language: Option<&str>,
) -> &'a str {
    localized_text_in(text, default_language, padnorm_i18n::language())
}

fn localized_text_in<'a>(
    text: &'a LocalizedText,
    default_language: Option<&str>,
    language: Language,
) -> &'a str {
    text.get(
        language.code(),
        default_language.unwrap_or(padnorm_plugin_api::DEFAULT_LANGUAGE),
    )
}

/// 声明不可读时仅使用可展示的目录名。
pub(in crate::ui) fn plugin_name(entry: &PluginEntry, language: Language) -> Cow<'_, str> {
    if let Some(name) = entry
        .manifest
        .as_ref()
        .map(|manifest| {
            localized_text_in(
                &manifest.name,
                manifest.default_language.as_deref(),
                language,
            )
        })
        .filter(|name| !name.is_empty())
    {
        return Cow::Borrowed(name);
    }
    entry.directory_label().map_or_else(
        || Cow::Borrowed(message::ui_unspecified()),
        std::ffi::OsStr::to_string_lossy,
    )
}

pub(in crate::ui) fn plugin_form<'a, Message: Clone + 'a>(
    palette: Palette,
    title: Option<&str>,
    fields: &[ConfigField],
    default_language: Option<&str>,
    device: Option<(&'a DeviceDefinition, InputCapabilities)>,
    on_change: impl Fn(usize, ConfigControl) -> Message + Clone + 'a,
) -> Element<'a, Message> {
    let mut content = column![].spacing(SECTION_SPACING).width(Fill);
    if let Some(title) = title {
        content = content.push(
            control_text::label(palette, title.to_owned()).color(palette.foreground_secondary),
        );
    }
    let buttons = std::cell::OnceCell::new();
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
            .spacing(SECTION_SPACING)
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
                let precision = [min, max, step]
                    .into_iter()
                    .map(|n| {
                        n.to_string()
                            .split_once('.')
                            .map_or(0, |(_, digits)| digits.len())
                    })
                    .max()
                    .unwrap_or_default();
                let sign = if min < 0.0 { "-" } else { "" };
                let magnitude = min.abs().max(max.abs());
                slider::view(
                    palette,
                    heading,
                    min..=max,
                    value,
                    step,
                    slider::Display {
                        text: padnorm_i18n::display::with_unit(value, &unit),
                        width_sample: format!("{sign}{magnitude:.precision$}{unit}"),
                    },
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
                let mut editor = column![heading].spacing(SECTION_SPACING);
                if let Some((device, capabilities)) = device {
                    let buttons = buttons.get_or_init(|| {
                        std::iter::once(None)
                            .chain(capabilities.press_sources().map(Some))
                            .collect::<Vec<_>>()
                    });
                    let selected = buttons
                        .iter()
                        .copied()
                        .find(|source| source.map(PressSource::control).as_ref() == value.as_ref());
                    let icons = visuals(device);
                    editor = editor.push(select::with_icon(
                        palette,
                        buttons,
                        selected,
                        Some(move |source: Option<PressSource>| {
                            on_change(
                                index,
                                ConfigControl::Button {
                                    value: source.map(PressSource::control),
                                },
                            )
                        }),
                        move |source| match *source {
                            Some(PressSource::Button(button)) => {
                                button_label(button, device).to_owned()
                            }
                            Some(PressSource::Touchpad(region, action)) => format!(
                                "{} · {}",
                                touchpad_label(region, capabilities),
                                touchpad_action_label(action)
                            ),
                            None => message::plugin_config_no_button().to_owned(),
                        },
                        move |source| {
                            let icon = match source {
                                Some(PressSource::Button(button)) => icons.button(button),
                                Some(PressSource::Touchpad(region, _)) => icons.touchpad(region),
                                None => {
                                    return iced_controls::graphics::embedded_svg(action::X).into();
                                }
                            };
                            recolor_icon(icon, iced_controls::style::Color::WHITE).into()
                        },
                    ));
                    if selected.is_none() {
                        editor = editor.push(
                            control_text::caption(
                                palette,
                                message::plugin_config_unsupported_button(),
                            )
                            .color(palette.warning),
                        );
                    }
                } else {
                    editor = editor.push(control_text::caption(
                        palette,
                        message::plugin_config_connect_hint(),
                    ));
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
            slider::parallel(first, editor(index, next), SECTION_SPACING)
        } else {
            first
        });
    }
    content.into()
}
