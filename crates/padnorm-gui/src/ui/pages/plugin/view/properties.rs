//! 插件属性栏、配置表单与集成信息。

use iced_controls::Element;
use iced_controls::button;
use iced_controls::graphics::operation_icon;
use iced_controls::layout as control_layout;
use iced_controls::layout::Fill;
use iced_controls::layout::column;
use iced_controls::layout::container;
use iced_controls::layout::row;
use iced_controls::layout::space;
use iced_controls::text as control_text;
use padnorm_core::plugins::PluginEntry;
use padnorm_core::plugins::PluginPhase;
use padnorm_core::plugins::PluginSource;
use padnorm_core::plugins::repository;
use padnorm_i18n::display::plugin_id;
use padnorm_i18n::message;
use padnorm_plugin_api::DiagnosticLevel;

use super::super::Message;
use super::super::Page;
use super::super::configuration;
use crate::assets::action;
use crate::assets::status;
use crate::ui::display::localized_text;
use crate::ui::display::plugin_name;
use crate::ui::theme::Palette;

impl Page {
    fn configuration_view<'a>(
        &'a self,
        palette: Palette,
        entry: &'a PluginEntry,
    ) -> Option<Element<'a, Message>> {
        let manifest = entry.manifest.as_ref()?;
        let saved = self.registry().configuration(&manifest.guid);
        if saved.fields.is_empty() {
            return None;
        }
        let configuration = self.configurations.get(&entry.directory).unwrap_or(&saved);
        Some(configuration::view(
            palette,
            Some(message::plugin_configuration()),
            &configuration.fields,
            manifest.default_language.as_deref(),
            self.device,
            |index, control| Message::Configure(entry.directory.clone(), index, control),
        ))
    }

    pub(in crate::ui) fn properties<'a>(
        &'a self,
        palette: Palette,
        catalog: &'a repository::Catalog,
    ) -> Element<'a, Message> {
        let online = self.online_selected.as_ref().and_then(|(source, guid)| {
            catalog
                .indexes
                .iter()
                .find(|index| index.source.enabled && &index.source.url == source)
                .and_then(|index| {
                    index
                        .plugins
                        .iter()
                        .find(|plugin| &plugin.release().guid == guid)
                        .map(|plugin| (&index.source, plugin))
                })
        });
        if let Some((source, plugin)) = online
            && self.installed(&plugin.release().guid).is_none()
        {
            return self.online_properties(palette, source, plugin);
        }
        let heading = row![
            control_text::label(palette, message::plugin_details())
                .color(palette.text_bright)
                .width(Fill),
            operation_icon(status::INFO, 15, palette.text),
        ]
        .spacing(8)
        .align_y(iced_controls::layout::Center);
        let Some(entry) = (if let Some((_, guid)) = &self.online_selected {
            self.installed(guid)
        } else {
            self.registry()
                .entries()
                .iter()
                .find(|entry| self.selected.as_ref() == Some(&entry.directory))
        }) else {
            return control_layout::property_panel(
                palette,
                column![
                    heading,
                    control_text::caption(palette, message::plugin_select_hint())
                ]
                .spacing(14),
                space(),
            );
        };
        let manifest = entry.manifest.as_deref();
        let registered = manifest.filter(|_| entry.is_registered());
        let summary = control_layout::selection_summary(
            palette,
            self.logo(palette, entry, 42),
            plugin_name(entry, padnorm_i18n::language()).into_owned(),
            Some(plugin_id(
                manifest.map_or(message::ui_unreadable(), |item| item.id.as_str()),
            )),
        );
        let online_metadata = online.or_else(|| {
            if entry.source != PluginSource::Online {
                return None;
            }
            catalog.indexes.iter().find_map(|index| {
                index
                    .plugins
                    .iter()
                    .find(|plugin| manifest.is_some_and(|item| item.guid == plugin.release().guid))
                    .map(|plugin| (&index.source, plugin))
            })
        });
        let source = match entry.source {
            PluginSource::Offline => message::ui_local(),
            PluginSource::Online => online_metadata.map_or(message::ui_online(), |(source, _)| {
                online_source_name(source)
            }),
        };
        let integration = integration(
            palette,
            source,
            manifest.map_or(message::ui_unreadable(), |item| item.guid.as_str()),
            [
                manifest.map_or("", |item| item.author.as_str()),
                online_metadata.map_or("", |(_, plugin)| plugin.listing().author.as_str()),
            ],
            [
                manifest.map_or("", |item| item.license.as_str()),
                online_metadata.map_or("", |(_, plugin)| plugin.listing().license.as_str()),
            ],
        );
        let capabilities = capabilities(palette, manifest);
        let mut state = column![
            control_text::label(palette, message::plugin_integration_status()).color(palette.text)
        ]
        .spacing(10)
        .width(Fill);
        if let Some(manifest) = registered {
            let has_controls = !manifest.buttons.is_empty()
                || !manifest.sticks.is_empty()
                || !manifest.triggers.is_empty();
            let mut hints = Vec::new();
            if has_controls {
                hints.push(message::plugin_available_in_mapping());
            }
            if !manifest.themes.is_empty() {
                hints.push(message::plugin_available_in_themes());
            }
            hints.push(message::plugin_identity_hint());
            for text in hints {
                state = state.push(
                    row![
                        operation_icon(status::CIRCLE_CHECK, 13, palette.success_outline),
                        control_text::caption(palette, text)
                    ]
                    .spacing(7)
                    .align_y(iced_controls::layout::Center),
                );
            }
            let status = if !has_controls && !manifest.themes.is_empty() {
                None
            } else if !self.enabled(entry) {
                Some((message::plugin_disabled(), palette.text))
            } else {
                match self.phases.get(&manifest.guid) {
                    Some(PluginPhase::Running) => {
                        Some((message::plugin_running(), palette.success_outline))
                    }
                    Some(PluginPhase::Starting) => Some((message::plugin_starting(), palette.text)),
                    // 失败原因由下方同一份分级诊断渲染，避免与运行状态重复。
                    Some(PluginPhase::Failed) => None,
                    None => Some((message::plugin_waiting_gamepad(), palette.text)),
                }
            };
            if let Some((text, color)) = status {
                state = state.push(control_text::caption(palette, text).color(color));
            }
        }
        // 插件诊断属右侧栏详情信息，内联分级渲染，不走 messages 弹窗。
        let id = manifest.map(|item| item.guid.as_str());
        let mut diagnostics: Vec<_> = entry
            .diagnostics
            .iter()
            .chain(self.icon_diagnostics(entry))
            .collect();
        for diagnostic in &self.diagnostics {
            if diagnostic.plugin.as_deref() == id
                && id.is_some()
                && registered.is_some()
                && !diagnostics.contains(&diagnostic)
            {
                diagnostics.push(diagnostic);
            }
        }
        for diagnostic in diagnostics {
            let text = padnorm_i18n::render(&diagnostic.message);
            let message: Element<'_, Message> = match diagnostic.level {
                DiagnosticLevel::Warning => control_text::caption(palette, text)
                    .color(palette.warning_text)
                    .into(),
                DiagnosticLevel::Error => row![
                    operation_icon(status::CIRCLE_X, 13, palette.danger),
                    control_text::caption(palette, text)
                        .color(palette.danger_text)
                        .width(Fill),
                ]
                .spacing(7)
                .align_y(iced_controls::layout::Center)
                .into(),
            };
            state = state.push(message);
        }
        let mut content = column![
            heading,
            summary,
            control_layout::divider(palette),
            integration,
            control_layout::divider(palette),
            capabilities,
            control_layout::divider(palette),
            state
        ]
        .spacing(14)
        .width(Fill);
        if registered.is_some()
            && let Some(configuration) = self.configuration_view(palette, entry)
        {
            content = content
                .push(control_layout::divider(palette))
                .push(configuration);
        }
        let pending = registered.and_then(|manifest| {
            let configuration = self.configurations.get(&entry.directory)?;
            let saved = self.registry().configuration(&manifest.guid);
            (&saved != configuration).then_some((saved, configuration))
        });
        let (label, icon, tone, foreground, action) = if let Some((saved, configuration)) = pending
        {
            (
                message::plugin_config_save(),
                action::CHECK,
                button::Tone::SuccessOutline,
                palette.success_text,
                Message::SaveConfiguration(entry.directory.clone(), saved, configuration.clone()),
            )
        } else {
            (
                message::plugin_uninstall(),
                action::TRASH,
                button::Tone::WarningOutline,
                palette.warning_text,
                Message::Uninstall(entry.directory.clone()),
            )
        };
        let action = button::view(
            palette,
            container(
                row![
                    operation_icon(icon, 14, foreground),
                    control_text::label(palette, label).color(foreground),
                ]
                .spacing(8)
                .align_y(iced_controls::layout::Center),
            )
            .center_x(Fill),
            tone,
        )
        .width(Fill)
        .height(40)
        .padding([10, 0])
        .on_press(action);
        let mut footer = column![
            control_text::caption(palette, message::plugin_uninstall_hint()).width(Fill),
            action
        ]
        .spacing(16)
        .width(Fill);
        if let Some((_, plugin)) = online
            && Self::has_update(plugin, Some(entry))
        {
            footer = footer.push(
                button::view(
                    palette,
                    container(control_text::label(
                        palette,
                        message::plugin_update_version(&plugin.release().version),
                    ))
                    .center_x(Fill),
                    button::Tone::Success,
                )
                .width(Fill)
                .height(40)
                .on_press_with(move || Message::Download(Box::new(plugin.clone()))),
            );
        }
        let locked = self.operation.running();
        control_layout::property_panel(
            palette,
            iced_controls::interaction::lock_input(locked, content),
            iced_controls::interaction::lock_input(locked, footer),
        )
    }
}

pub(super) fn capabilities(
    palette: Palette,
    manifest: Option<&padnorm_plugin_api::Manifest>,
) -> Element<'_, Message> {
    let mut capabilities =
        column![control_text::label(palette, message::plugin_capabilities()).color(palette.text)]
            .spacing(10)
            .width(Fill);
    if let Some(manifest) = manifest {
        for (name, items) in [
            (message::plugin_buttons(), &manifest.buttons),
            (message::ui_stick(), &manifest.sticks),
            (message::ui_trigger(), &manifest.triggers),
        ] {
            for item in items {
                capabilities = capabilities.push(detail_row(
                    palette,
                    name,
                    localized_text(&item.name, manifest.default_language.as_deref()).to_owned(),
                ));
            }
        }
        for item in &manifest.themes {
            capabilities = capabilities.push(detail_row(
                palette,
                message::settings_color_theme(),
                localized_text(&item.name, manifest.default_language.as_deref()).to_owned(),
            ));
        }
        if manifest.buttons.is_empty()
            && manifest.sticks.is_empty()
            && manifest.triggers.is_empty()
            && manifest.themes.is_empty()
        {
            capabilities = capabilities.push(control_text::caption(
                palette,
                message::plugin_no_extra_controls(),
            ));
        }
    } else {
        capabilities = capabilities.push(control_text::caption(
            palette,
            message::plugin_unreadable_capabilities(),
        ));
    }
    capabilities.into()
}

pub(super) fn online_source_name(source: &repository::Source) -> &'static str {
    if source.is_official() {
        message::ui_official()
    } else {
        message::ui_third_party()
    }
}

pub(super) fn integration(
    palette: Palette,
    source: &str,
    guid: &str,
    authors: [&str; 2],
    licenses: [&str; 2],
) -> Element<'static, Message> {
    let author = authors
        .into_iter()
        .find(|author| !author.is_empty())
        .unwrap_or(message::ui_unspecified());
    let license = licenses
        .into_iter()
        .find(|license| !license.trim().is_empty())
        .unwrap_or(message::plugin_license_reserved());
    column![
        control_text::label(palette, message::plugin_integration()).color(palette.text),
        detail_row(palette, message::ui_source(), source.to_owned()),
        detail_row(palette, message::ui_author(), author.to_owned()),
        detail_row(palette, message::plugin_license(), license.to_owned()),
        guid_row(palette, guid),
    ]
    .spacing(10)
    .width(Fill)
    .into()
}

fn guid_row(palette: Palette, guid: &str) -> Element<'static, Message> {
    // 在第三个连字符后固定分行，避免不同字符宽度和断词规则改变 GUID 分组。
    let value = guid.match_indices('-').nth(2).map_or_else(
        || guid.to_owned(),
        |(index, _)| format!("{}\n{}", &guid[..=index], &guid[index + 1..]),
    );
    detail_row(palette, "GUID", value)
}

fn detail_row<'a>(palette: Palette, name: &'a str, value: String) -> Element<'a, Message> {
    row![
        control_text::caption(palette, name),
        control_text::caption(palette, value)
            .color(palette.text_primary)
            .width(Fill)
            .wrapping(iced_controls::text::text::Wrapping::WordOrGlyph)
            .align_x(iced_controls::layout::alignment::Horizontal::Right)
    ]
    .spacing(8)
    .width(Fill)
    .into()
}
