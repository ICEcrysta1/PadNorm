//! 映射工作区内其他配置页的标题与分类。

use iced::Border;
use iced::Element;
use iced::Fill;
use iced::Font;
use iced::Padding;
use iced::Pixels;
use iced::font;
use iced::widget::column;
use iced::widget::container;
use iced::widget::row;

use super::super::Message;
use super::super::workspace::Message as WorkspaceMessage;
use super::super::workspace::Workspace;
use crate::assets::action;
use crate::i18n::message;
use crate::mapping::gamepad::device::models::DEVICES;
use crate::mapping::gamepad::device::models::DeviceDefinition;
use crate::ui::controls;
use crate::ui::pages::catalog::Catalog;
use crate::ui::pages::catalog::check_icon;
use crate::ui::pages::catalog::profile_icon;
use crate::ui::pages::catalog::profile_name;
use crate::ui::theme;
use crate::ui::theme::Palette;

pub(in crate::ui::pages) fn view(
    palette: Palette,
    mapping: &Workspace,
    catalog: &Catalog,
) -> Element<'static, WorkspaceMessage> {
    let workspace = message::ui_workspace();
    let title = message::other_configuration_title();
    let selected = mapping
        .selected
        .and_then(|id| mapping.pages.get(id).zip(catalog.snapshot(id)));
    let (breadcrumb, profile, discard, save) = match selected {
        Some((page, baseline)) => {
            let id = page.device.id;
            let device = page.device.name;
            let profile = profile_name(&baseline.settings.devices[id].active);
            let dirty = page.dirty();
            let on_message = |message| WorkspaceMessage::ButtonMapping(id, message);
            (
                format!("{workspace}   /   {device}   /   {profile}   /   {title}"),
                Some(profile.to_owned()),
                (dirty || page.conflict).then(|| on_message(Message::Discard)),
                dirty.then(|| on_message(Message::Save)),
            )
        }
        None => (format!("{workspace}   /   {title}"), None, None, None),
    };
    let reload = controls::button(
        palette,
        row![
            controls::operation_icon(action::ROTATE_CCW, 14, palette.text_primary)
                .opacity(if discard.is_some() { 1.0_f32 } else { 0.5_f32 }),
            controls::label(palette, message::ui_reload()).color_maybe(None::<iced::Color>),
        ]
        .spacing(7)
        .align_y(iced::Center),
        controls::ButtonTone::Standard,
    )
    .height(38)
    .on_press_maybe(discard);
    let save_button = controls::button(
        palette,
        row![
            check_icon(14, palette.success_foreground).opacity(if save.is_some() {
                1.0_f32
            } else {
                0.5_f32
            }),
            controls::label(palette, message::ui_save_apply()).color_maybe(None::<iced::Color>),
        ]
        .spacing(7)
        .align_y(iced::Center),
        controls::ButtonTone::Success,
    )
    .height(38)
    .on_press_maybe(save);
    let save_button = controls::lock_input(catalog.busy() && !catalog.mapping_busy(), save_button);
    let header = column![
        controls::caption(palette, breadcrumb),
        row![
            controls::label(palette, title)
                .font(Font {
                    weight: font::Weight::Semibold,
                    ..theme::FONT
                })
                .size(24)
                .line_height(Pixels(35.0))
                .color(palette.text_bright)
                .width(Fill),
            reload,
            save_button,
        ]
        .spacing(8)
        .align_y(iced::Center),
    ]
    .spacing(5);
    let mut header = column![header].spacing(20);
    if let Some(profile) = profile {
        let profile_bar = container(
            row![
                profile_icon(palette, true),
                controls::label(palette, profile).color(palette.text_bright),
            ]
            .spacing(9)
            .align_y(iced::Center),
        )
        .padding(12)
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(palette.control.into()),
            border: Border {
                radius: 6.0.into(),
                ..Border::default()
            },
            ..Default::default()
        });
        header = header.push(profile_bar);
    }
    let output_models: Vec<_> = std::iter::once(None)
        .chain(DEVICES.iter().copied().map(Some))
        .collect();
    let output_model = selected.and_then(|(page, _)| {
        output_models
            .iter()
            .copied()
            .find(|model| model.map(|model| model.kind) == page.draft.output)
    });
    let set_output = selected.map(|(page, _)| {
        let id = page.device.id;
        move |model: Option<&'static DeviceDefinition>| {
            WorkspaceMessage::ButtonMapping(id, Message::OutputModel(model.map(|model| model.kind)))
        }
    });
    let follow_device = message::other_configuration_follow_device();
    let output = column![
        container(controls::caption(
            palette,
            message::other_configuration_output_model(),
        ))
        .padding(Padding::ZERO.bottom(10.0)),
        container(
            row![
                controls::label(palette, message::other_configuration_output_mode())
                    .line_height(Pixels(19.0))
                    .width(Fill),
                container(controls::select(
                    palette,
                    &output_models,
                    output_model,
                    set_output,
                    move |model| model.map_or(follow_device, |model| model.name).to_owned(),
                    7,
                    (theme::CAPTION_SIZE, 16.0),
                ))
                .width(200),
            ]
            .width(Fill)
            .height(38)
            .spacing(12)
            .align_y(iced::Center),
        )
        .padding(12),
        controls::divider(palette),
    ];
    let categories = column![
        output,
        controls::caption(palette, message::other_configuration_adaptive_triggers()),
    ]
    .spacing(20);
    controls::lock_input(
        catalog.mapping_busy(),
        controls::list_panel(palette, header, categories),
    )
}
