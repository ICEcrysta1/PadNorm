//! 插件标题固定，左侧 README 和右侧信息及全局配置分别滚动。

use iced_controls::Element;
use iced_controls::interaction::lock_input;
use iced_controls::layout as control_layout;
use iced_controls::layout::Fill;
use iced_controls::layout::Padding;
use iced_controls::layout::column;
use iced_controls::layout::container;
use iced_controls::layout::list_panel;
use iced_controls::layout::panel_body;
use iced_controls::layout::row;
use iced_controls::layout::space;
use iced_controls::markdown;
use iced_controls::text as control_text;
use padnorm_core::plugins::PluginEntry;
use padnorm_core::plugins::repository::Catalog;
use padnorm_i18n::message;

use super::super::Message;
use super::super::Page;
use super::list::Entry;
use super::title;
use crate::ui::app::theme::PANEL_PADDING;
use crate::ui::app::theme::Palette;
use crate::ui::app::theme::SECTION_SPACING;
use crate::ui::workspace::PROPERTY_INDENT;
use crate::ui::workspace::centered_content;
use crate::ui::workspace::plugin_form;

const SIDEBAR_WIDTH: f32 = 264.0;

impl Page {
    pub(super) fn properties<'a, M: Clone + 'a>(
        &'a self,
        palette: Palette,
        item: Option<&Entry<'a>>,
        catalog: &Catalog,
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
        .padding(Padding::ZERO.right(PANEL_PADDING))
        .width(Fill);
        let body: Element<'_, Message> = match self.document(catalog) {
            Some(Ok(items)) => markdown::view(palette, items).map(Message::OpenLink),
            Some(Err(error)) => control_text::caption(palette, padnorm_i18n::render(error))
                .color(palette.warning)
                .into(),
            None => space().into(),
        };
        let header = column![
            title::view(palette, item, refresh, on_message),
            control_layout::divider(palette, palette.outline_secondary),
        ]
        .spacing(SECTION_SPACING)
        .padding(Padding::new(PANEL_PADDING).bottom(0));
        let locked = self.operation.running();
        // 正文右内距容纳自己的滚动条，右栏从元数据标题的左边缘开始。
        let padding = Padding::new(PANEL_PADDING);
        let document = panel_body(palette, lock_input(locked, centered_content(body)), padding);
        let sidebar =
            panel_body(palette, lock_input(locked, sidebar), padding.left(0)).width(SIDEBAR_WIDTH);
        column![
            lock_input(locked, header),
            Element::from(row![document, sidebar].height(Fill)).map(on_message)
        ]
        .into()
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
            |index, control| {
                Message::Configure(
                    self.registry().clone(),
                    entry.directory.clone(),
                    index,
                    control,
                )
            },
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
