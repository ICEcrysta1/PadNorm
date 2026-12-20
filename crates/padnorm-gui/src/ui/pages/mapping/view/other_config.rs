//! 映射工作区内其他配置页的标题与分类。

use iced_controls::Element;
use iced_controls::interaction::lock_input;
use iced_controls::layout::column;
use iced_controls::layout::container;
use iced_controls::layout::list_panel;
use iced_controls::select;
use iced_controls::text::label;
use iced_controls::toggle;
use padnorm_core::mapping::TouchpadSide;
use padnorm_core::mapping::gamepad::models::OutputKind;
use padnorm_i18n::message;

use super::super::Message;
use super::super::Page;
use super::super::workspace::Message as WorkspaceMessage;
use super::super::workspace::Workspace;
use super::layout;
use crate::assets::keys::touchpad_label;
use crate::ui::app::theme::Palette;
use crate::ui::pages::catalog::Catalog;
use crate::ui::workspace::View;
use crate::ui::workspace::section_style;
use crate::ui::workspace::setting_row;
use crate::ui::workspace::setting_rows;

pub(in crate::ui::pages) fn view<'a>(
    palette: Palette,
    mapping: &'a Workspace,
    catalog: &'a Catalog,
) -> View<'a, WorkspaceMessage> {
    let selected = mapping.current(catalog);
    let locked = catalog.mapping_busy();
    let page = selected.map(|(page, _)| page);
    View::new(move |palette| lock_input(locked, categories(palette, page))).header(lock_input(
        locked,
        layout::header(palette, selected, catalog),
    ))
}

fn categories(palette: Palette, selected: Option<&Page>) -> Element<'_, WorkspaceMessage> {
    let dimensions = section_style(palette).dimensions;
    let category = |title: &'static str, item: Option<_>| {
        column![
            container(label(palette, title).color(palette.secondary))
                .padding(dimensions.section_padding),
            item.map(|item| setting_rows([item])),
        ]
        .spacing(dimensions.section_spacing)
    };
    let output_models: Vec<_> = std::iter::once(None)
        .chain(OutputKind::ALL.into_iter().map(Some))
        .collect();
    let output_model = selected.map(|page| page.draft.output);
    let set_output = selected.map(|page| {
        let id = page.device.id;
        move |model| WorkspaceMessage::ButtonMapping(id, Message::OutputModel(model))
    });
    let default_label = message::other_configuration_default_output();
    let default_output = selected.map(|page| page.device.default_output.name());
    let output = setting_row(
        palette,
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
        ))
        .width(200),
    );
    let mut categories = column![category(
        message::other_configuration_output_model(),
        Some(output)
    )]
    .spacing(dimensions.list_spacing);
    if let Some(page) = selected {
        for id in page.capabilities.touchpads() {
            let split = page.draft.touchpad_split[id];
            let title = touchpad_label(id.region(TouchpadSide::Whole), page.capabilities);
            let row = setting_row(
                palette,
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
            );
            categories = categories.push(category(title, Some(row)));
        }
    }
    categories = categories.push(category(
        message::other_configuration_adaptive_triggers(),
        None,
    ));
    list_panel(palette, None, categories)
}
