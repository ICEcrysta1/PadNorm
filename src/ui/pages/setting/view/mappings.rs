//! 持久映射开关与设备列表。

use std::collections::BTreeMap;

use iced::Element;
use iced::Fill;
use iced::Padding;
use iced::Pixels;
use iced::widget::column;
use iced::widget::container;
use iced::widget::row;

use crate::assets::action;
use crate::i18n::message;
use crate::ui::controls;
use crate::ui::controls::operation_icon;
use crate::ui::theme::Palette;

use super::super::Message;

pub(super) fn view(
    palette: Palette,
    restore_mapping: bool,
    mappings: &BTreeMap<String, String>,
) -> Element<'_, Message> {
    let mut mapping = column![
        container(controls::caption(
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
                    controls::label(palette, message::settings_restore_mapping())
                        .line_height(Pixels(19.0)),
                    controls::caption(palette, message::settings_restore_mapping_hint())
                        .line_height(Pixels(16.0)),
                ]
                .spacing(3)
                .width(Fill),
                controls::toggle(
                    palette,
                    restore_mapping,
                    Some(Message::RestoreMapping(!restore_mapping))
                ),
            ]
            .spacing(12)
            .align_y(iced::Center),
        )
        .padding(12),
        controls::divider(palette),
    ];
    for (id, name) in mappings {
        mapping = mapping
            .push(
                container(
                    row![
                        controls::label(
                            palette,
                            if name.is_empty() {
                                message::settings_remembered_controller()
                            } else {
                                name.as_str()
                            }
                        )
                        .line_height(Pixels(19.0))
                        .width(Fill),
                        controls::button(
                            palette,
                            container(operation_icon(action::TRASH, 13, palette.text)).center(30),
                            controls::ButtonTone::Outline,
                        )
                        .width(30)
                        .height(30)
                        .padding(0)
                        .on_press(Message::RemoveMapping(id.clone())),
                    ]
                    .spacing(12)
                    .align_y(iced::Center),
                )
                .padding(12),
            )
            .push(controls::divider(palette));
    }
    if mappings.is_empty() {
        mapping = mapping.push(
            container(controls::caption(
                palette,
                message::settings_no_remembered_devices(),
            ))
            .padding(12),
        );
    }
    mapping.into()
}
