//! 插件详情保留固定标题，正文右侧放置信息和全局配置。

use iced_controls::Element;
use iced_controls::interaction::lock_input;
use iced_controls::layout as control_layout;
use iced_controls::layout::Fill;
use iced_controls::layout::Padding;
use iced_controls::layout::column;
use iced_controls::layout::container;
use iced_controls::layout::list_panel;
use iced_controls::text as control_text;
use padnorm_core::plugins::PluginEntry;
use padnorm_i18n::message;

use super::super::Message;
use super::super::Page;
use super::list::Entry;
use super::title;
use crate::ui::app::theme::PANEL_PADDING;
use crate::ui::app::theme::Palette;
use crate::ui::app::theme::SECTION_SPACING;
use crate::ui::workspace::PROPERTY_INDENT;
use crate::ui::workspace::plugin_form;

const SIDEBAR_WIDTH: f32 = 264.0;

impl Page {
    pub(super) fn properties<'a, M: Clone + 'a>(
        &'a self,
        palette: Palette,
        item: Option<&Entry<'a>>,
        refresh: Option<&M>,
        on_message: fn(Message) -> M,
    ) -> Element<'a, M> {
        let Some(item) = item else {
            return list_panel(
                palette,
                None,
                control_text::caption(palette, message::plugin_select_hint()),
            );
        };
        let installed = item.origin.installed();
        let configuration = installed
            .filter(|entry| entry.is_registered())
            .and_then(|entry| self.configuration_view(palette, entry))
            .map(|form| section(palette, message::plugin_global_configuration(), form));
        let sidebar = column![
            section(
                palette,
                message::plugin_information(),
                self.information(palette, item)
            ),
            configuration,
            installed.and_then(|entry| self.diagnostics_view(palette, entry)),
        ]
        .spacing(SECTION_SPACING)
        .padding(PANEL_PADDING)
        .width(SIDEBAR_WIDTH);
        let details = container(sidebar).align_right(Fill);
        let header = column![
            title::view(palette, item, refresh, on_message),
            control_layout::divider(palette, palette.outline_secondary),
        ]
        .spacing(SECTION_SPACING)
        .padding(Padding::new(PANEL_PADDING).bottom(0));
        let locked = self.operation.running();
        list_panel(
            palette,
            Some(lock_input(locked, header)),
            lock_input(locked, details).map(on_message),
        )
    }

    fn configuration_view<'a>(
        &'a self,
        palette: Palette,
        entry: &'a PluginEntry,
    ) -> Option<Element<'a, Message>> {
        let manifest = entry.manifest.as_ref()?;
        let saved = self.registry().global_config(&manifest.guid);
        if saved.fields.is_empty() {
            return None;
        }
        let configuration = self.configurations.get(&entry.directory).unwrap_or(&saved);
        Some(plugin_form(
            palette,
            None,
            &configuration.fields,
            manifest.default_language.as_deref(),
            self.device,
            |index, control| Message::Configure(entry.directory.clone(), index, control),
        ))
    }
}

fn section<'a>(
    palette: Palette,
    title: &'a str,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    column![
        control_text::label(palette, title).color(palette.foreground_secondary),
        container(content).padding(PROPERTY_INDENT).width(Fill)
    ]
    .width(Fill)
    .spacing(12)
    .into()
}
