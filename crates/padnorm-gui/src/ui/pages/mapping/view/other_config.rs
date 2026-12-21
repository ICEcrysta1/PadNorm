//! 其他配置沿用映射页头和草稿，按输出型号与物理触摸板分组。

use iced_controls::Element;
use iced_controls::interaction::lock_input;
use iced_controls::layout::select_row;
use iced_controls::layout::setting_row;
use iced_controls::toggle;
use padnorm_core::mapping::TouchpadId;
use padnorm_core::mapping::TouchpadSide;
use padnorm_core::mapping::gamepad::models::OutputKind;
use padnorm_i18n::message;

use super::super::Message;
use super::super::Page;
use super::super::workspace::Message as WorkspaceMessage;
use super::super::workspace::Section;
use super::super::workspace::Workspace;
use super::layout;
use crate::assets::keys::touchpad_label;
use crate::ui::app::theme::Palette;
use crate::ui::pages::catalog::Catalog;
use crate::ui::workspace::View;
use crate::ui::workspace::settings_panel;
use crate::ui::workspace::settings_section;

impl Workspace {
    pub(in crate::ui::pages) fn other_config<'a>(
        &'a self,
        palette: Palette,
        catalog: &'a Catalog,
    ) -> View<'a, WorkspaceMessage> {
        let selected = self.current(catalog);
        let locked = catalog.locks_mapping();
        let page = selected.map(|(page, _)| page);
        View::new(move |palette| {
            let mut sections = vec![settings_section(
                palette,
                message::other_configuration_output_model(),
                self.sections.get(&Section::Output),
                WorkspaceMessage::ToggleSection(Section::Output),
                || output_mode(palette, page),
            )];
            if let Some(page) = page {
                for id in page.capabilities.touchpads() {
                    let section = Section::Touchpad(id);
                    sections.push(settings_section(
                        palette,
                        touchpad_label(id.region(TouchpadSide::Whole), page.capabilities),
                        self.sections.get(&section),
                        WorkspaceMessage::ToggleSection(section),
                        || touchpad_split(palette, page, id),
                    ));
                }
            }
            settings_panel(palette, locked, sections)
        })
        .header(lock_input(
            locked,
            layout::header(palette, selected, catalog),
        ))
    }
}

fn output_mode(palette: Palette, selected: Option<&Page>) -> Element<'_, WorkspaceMessage> {
    let output_models: Vec<_> = std::iter::once(None)
        .chain(OutputKind::ALL.into_iter().map(Some))
        .collect();
    let output_model = selected.map(|page| page.draft.output);
    let set_output = selected.map(|page| {
        let id = page.device.id;
        move |model| WorkspaceMessage::ForDevice(id, Message::OutputModel(model))
    });
    let default_label = message::other_configuration_default_output();
    let default_output = selected.map(|page| page.device.default_output.name());
    select_row(
        palette,
        message::other_configuration_output_mode(),
        message::other_configuration_output_mode_hint(),
        &output_models,
        output_model,
        set_output,
        move |model| match (model, default_output) {
            (Some(kind), _) => kind.name().to_owned(),
            (None, Some(name)) => padnorm_i18n::display::detail(default_label, name),
            (None, None) => default_label.to_owned(),
        },
    )
}

fn touchpad_split(palette: Palette, page: &Page, id: TouchpadId) -> Element<'_, WorkspaceMessage> {
    let split = page.draft.touchpad_split[id];
    setting_row(
        palette,
        message::other_configuration_touchpad_split(),
        message::other_configuration_touchpad_split_hint(),
        toggle::view(
            palette,
            split,
            Some(WorkspaceMessage::ForDevice(
                page.device.id,
                Message::TouchpadSplit(id, !split),
            )),
        ),
    )
}
