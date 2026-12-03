//! 持久映射开关与设备列表。

use std::collections::BTreeMap;

use iced_controls::Element;
use iced_controls::button;
use iced_controls::graphics::operation_icon;
use iced_controls::layout as control_layout;
use iced_controls::layout::Fill;
use iced_controls::layout::Padding;
use iced_controls::layout::Pixels;
use iced_controls::layout::column;
use iced_controls::layout::container;
use iced_controls::layout::row;
use iced_controls::text as control_text;
use iced_controls::toggle;
use padnorm_i18n::message;

use super::super::Message;
use crate::assets::action;
use crate::ui::theme::Palette;

pub(super) fn view(
    palette: Palette,
    restore_mapping: bool,
    mappings: &BTreeMap<String, String>,
) -> Element<'_, Message> {
    let mut mapping = column![
        container(control_text::caption(
            palette,
            message::settings_persistent_mapping()
        ))
        .padding(Padding {
            bottom: 10.0,
            ..Padding::ZERO
        }),
        container(
            row![
                column![
                    control_text::label(palette, message::settings_restore_mapping())
                        .line_height(Pixels(19.0)),
                    control_text::caption(palette, message::settings_restore_mapping_hint())
                        .line_height(Pixels(16.0)),
                ]
                .spacing(3)
                .width(Fill),
                toggle::view(
                    palette,
                    restore_mapping,
                    Some(Message::RestoreMapping(!restore_mapping))
                ),
            ]
            .spacing(12)
            .align_y(iced_controls::layout::Center),
        )
        .padding(12),
        control_layout::divider(palette),
    ];
    for (id, name) in mappings {
        mapping = mapping
            .push(
                container(
                    row![
                        control_text::label(
                            palette,
                            if name.is_empty() {
                                message::settings_remembered_controller()
                            } else {
                                name.as_str()
                            }
                        )
                        .line_height(Pixels(19.0))
                        .width(Fill),
                        button::view(
                            palette,
                            container(operation_icon(action::TRASH, 13, palette.text)).center(30),
                            button::Tone::Outline,
                        )
                        .width(30)
                        .height(30)
                        .padding(0)
                        .on_press(Message::RemoveMapping(id.clone())),
                    ]
                    .spacing(12)
                    .align_y(iced_controls::layout::Center),
                )
                .padding(12),
            )
            .push(control_layout::divider(palette));
    }
    if mappings.is_empty() {
        mapping = mapping.push(
            container(control_text::caption(
                palette,
                message::settings_no_remembered_devices(),
            ))
            .padding(12),
        );
    }
    mapping.into()
}
