//! 映射工作区内其他配置页的标题与分类。

use iced_controls::Element;
use iced_controls::layout as control_layout;
use iced_controls::layout::Padding;
use iced_controls::layout::column;
use iced_controls::layout::container;
use iced_controls::select;
use iced_controls::text as control_text;
use iced_controls::toggle;
use padnorm_core::mapping::TouchpadSide;
use padnorm_core::mapping::gamepad::models::OutputKind;
use padnorm_i18n::message;

use super::super::Message;
use super::super::workspace::Message as WorkspaceMessage;
use super::super::workspace::Workspace;
use super::layout;
use crate::ui::pages::catalog::Catalog;
use crate::ui::pages::catalog::profile_name;
use crate::ui::pages::setting::setting_row;
use crate::ui::theme;
use crate::ui::theme::Palette;

pub(in crate::ui::pages) fn view<'a>(
    palette: Palette,
    mapping: &Workspace,
    catalog: &'a Catalog,
) -> Element<'a, WorkspaceMessage> {
    let workspace = message::ui_workspace();
    let title = message::other_configuration_title();
    let selected = mapping
        .selected
        .and_then(|id| mapping.pages.get(id).zip(catalog.snapshot(id)));
    let (breadcrumb, profile) = match selected {
        Some((page, baseline)) => {
            let device = crate::ui::pages::input_name(page.device);
            let profile = profile_name(&baseline.settings.devices[page.device.id].active);
            (
                padnorm_i18n::display::breadcrumb(&[workspace, device, profile, title]),
                Some(profile),
            )
        }
        None => (padnorm_i18n::display::breadcrumb(&[workspace, title]), None),
    };
    let header = layout::header(
        palette,
        breadcrumb,
        title,
        selected.map(|(page, _)| page),
        catalog,
    );
    let mut header = column![header].spacing(20);
    if let Some(profile) = profile {
        header = header.push(layout::profile_bar(palette, profile, None));
    }
    let output_models: Vec<_> = std::iter::once(None)
        .chain(OutputKind::ALL.into_iter().map(Some))
        .collect();
    let output_model = selected.map(|(page, _)| page.draft.output);
    let set_output = selected.map(|(page, _)| {
        let id = page.device.id;
        move |model| WorkspaceMessage::ButtonMapping(id, Message::OutputModel(model))
    });
    let default_label = message::other_configuration_default_output();
    let default_output = selected.map(|(page, _)| page.device.default_output.name());
    let mut categories = column![category(
        palette,
        message::other_configuration_output_model(),
        message::other_configuration_output_mode(),
        message::other_configuration_output_mode_hint(),
        container(select::view(
            palette,
            &output_models,
            output_model,
            set_output,
            move |model| match (model, default_output) {
                (Some(kind), _) => kind.name().to_owned(),
                (None, Some(name)) => padnorm_i18n::display::detail(default_label, name),
                (None, None) => default_label.to_owned(),
            },
            7,
            (theme::CAPTION_SIZE, 16.0),
        ))
        .width(200),
    )];
    if let Some((page, _)) = selected {
        for id in page.capabilities.touchpads() {
            let split = page.draft.touchpad_split[id];
            categories = categories.push(category(
                palette,
                super::icons::touchpad_label(id.region(TouchpadSide::Whole), page.capabilities),
                message::other_configuration_touchpad_split(),
                message::other_configuration_touchpad_split_hint(),
                toggle::view(
                    palette,
                    split,
                    Some(WorkspaceMessage::ButtonMapping(
                        page.device.id,
                        Message::TouchpadSplit(id, !split),
                    )),
                ),
            ));
        }
    }
    let categories = categories
        .push(control_text::caption(
            palette,
            message::other_configuration_adaptive_triggers(),
        ))
        .spacing(20);
    iced_controls::interaction::lock_input(
        catalog.mapping_busy(),
        control_layout::list_panel(palette, header, categories),
    )
}

fn category<'a>(
    palette: Palette,
    title: &'static str,
    label: &'static str,
    hint: &'static str,
    control: impl Into<Element<'a, WorkspaceMessage>>,
) -> Element<'a, WorkspaceMessage> {
    column![
        container(control_text::caption(palette, title)).padding(Padding::ZERO.bottom(10.0)),
        setting_row(palette, label, hint, control),
        control_layout::divider(palette),
    ]
    .into()
}
