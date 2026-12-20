//! 根据选中项展示已安装插件配置或在线预览，共用集成信息和能力声明。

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
use padnorm_core::plugins::DiagnosticLevel;
use padnorm_core::plugins::PluginCapabilities;
use padnorm_core::plugins::PluginEntry;
use padnorm_core::plugins::PluginPhase;
use padnorm_core::plugins::PluginSource;
use padnorm_core::plugins::repository;
use padnorm_i18n::message;
use padnorm_plugin_api::ControlKind;

use super::super::Message;
use super::super::Page;
use crate::assets::action;
use crate::assets::status;
use crate::ui::app::localized_text;
use crate::ui::app::theme::ICON_SIZE;
use crate::ui::app::theme::Palette;
use crate::ui::app::theme::SECTION_SPACING;
use crate::ui::workspace::PROPERTY_INDENT;
use crate::ui::workspace::action_button;
use crate::ui::workspace::plugin_form;

impl Page {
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
        Some(plugin_form::view(
            palette,
            None,
            &configuration.fields,
            manifest.default_language.as_deref(),
            self.device,
            |index, control| Message::Configure(entry.directory.clone(), index, control),
        ))
    }

    pub(super) fn properties<'a>(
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
                None,
                control_text::caption(palette, message::plugin_select_hint()),
                space(),
            );
        };
        let manifest = entry.manifest.as_deref();
        let registered = manifest.filter(|_| entry.is_registered());
        let online_metadata = online.or_else(|| {
            if entry.source != PluginSource::Online {
                return None;
            }
            catalog.indexes.iter().find_map(|index| {
                index
                    .plugins
                    .iter()
                    .find(|plugin| {
                        registered.is_some_and(|item| item.guid == plugin.release().guid)
                    })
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
        let mut state = column![].spacing(SECTION_SPACING).width(Fill);
        if let Some(manifest) = registered {
            let available = PluginCapabilities::of(manifest);
            let mut hints = Vec::new();
            if available.mapping {
                hints.push(message::plugin_available_in_mapping());
            }
            if available.themes {
                hints.push(message::plugin_available_in_themes());
            }
            hints.push(message::plugin_identity_hint());
            for text in hints {
                state = state.push(
                    row![
                        operation_icon(status::CIRCLE_CHECK, ICON_SIZE, palette.success_outline),
                        control_text::label(palette, text).color(palette.success_text)
                    ]
                    .spacing(8)
                    .align_y(iced_controls::layout::Center),
                );
            }
            let status = match self.registry().plugin_phase(entry, &self.phases) {
                Some(PluginPhase::Disabled) => {
                    Some((message::plugin_disabled(), palette.secondary))
                }
                Some(PluginPhase::WaitingForGamepad) => {
                    Some((message::plugin_waiting_gamepad(), palette.secondary))
                }
                Some(PluginPhase::Running) => {
                    Some((message::plugin_running(), palette.success_text))
                }
                Some(PluginPhase::Starting) => {
                    Some((message::plugin_starting(), palette.secondary))
                }
                // 失败原因由下方同一份分级诊断渲染，避免与运行状态重复。
                Some(PluginPhase::Failed) | None => None,
            };
            if let Some((text, color)) = status {
                state = state.push(control_text::caption(palette, text).color(color));
            }
        }
        // 插件诊断在当前属性中分级展示。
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
                    operation_icon(status::CIRCLE_X, ICON_SIZE, palette.danger),
                    control_text::caption(palette, text)
                        .color(palette.danger_text)
                        .width(Fill),
                ]
                .spacing(8)
                .align_y(iced_controls::layout::Center)
                .into(),
            };
            state = state.push(message);
        }
        let mut content = column![
            integration,
            capabilities,
            section(palette, message::plugin_integration_status(), state)
        ]
        .spacing(SECTION_SPACING)
        .width(Fill);
        if registered.is_some()
            && let Some(configuration) = self.configuration_view(palette, entry)
        {
            content = content.push(section(
                palette,
                message::plugin_configuration(),
                configuration,
            ));
        }
        let uninstall = action_button(
            palette,
            action::TRASH,
            message::plugin_uninstall(),
            button::Tone::WarningOutline,
            Fill,
        )
        .on_press(Message::Uninstall(entry.directory.clone()));
        let mut footer = column![uninstall].spacing(8).width(Fill);
        if let Some((source, plugin)) = online_metadata
            && source.enabled
            && Self::has_update(plugin, Some(entry))
        {
            footer = footer.push(
                button::view(
                    palette,
                    container(
                        control_text::label(
                            palette,
                            message::plugin_update_version(&plugin.release().version),
                        )
                        .color(palette.success_foreground),
                    )
                    .center_x(Fill),
                    button::Tone::Success,
                )
                .width(Fill)
                .on_press_with(move || Message::Download(Box::new(plugin.clone()))),
            );
        }
        let locked = self.operation.running();
        control_layout::property_panel(
            palette,
            None,
            iced_controls::interaction::lock_input(locked, content),
            iced_controls::interaction::lock_input(locked, footer),
        )
    }

    fn online_properties<'a>(
        &'a self,
        palette: Palette,
        source: &'a repository::Source,
        plugin: &'a repository::Plugin,
    ) -> Element<'a, Message> {
        let content = column![
            integration(
                palette,
                online_source_name(source),
                &plugin.release().guid,
                [&plugin.listing().author, ""],
                [
                    &plugin.listing().license,
                    plugin.manifest().map_or("", |item| item.license.as_str()),
                ],
            ),
            if plugin.is_preview_pending() {
                section(
                    palette,
                    message::plugin_capabilities(),
                    control_text::caption(palette, message::ui_reading()),
                )
            } else {
                capabilities(palette, plugin.manifest())
            },
        ]
        .spacing(SECTION_SPACING)
        .width(Fill);
        // 预览抓取错误经 messages 原生弹窗投递，详情不再内联错误文本。
        let footer = action_button(
            palette,
            action::DOWNLOAD,
            message::plugin_install(),
            button::Tone::Success,
            Fill,
        )
        .on_press_with(move || Message::Download(Box::new(plugin.clone())));
        control_layout::property_panel(
            palette,
            None,
            content,
            iced_controls::interaction::lock_input(self.operation.running(), footer),
        )
    }
}

fn section<'a>(
    palette: Palette,
    title: &'a str,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    column![
        control_text::label(palette, title),
        container(content).padding(PROPERTY_INDENT).width(Fill)
    ]
    .width(Fill)
    .spacing(SECTION_SPACING)
    .into()
}

fn capabilities(
    palette: Palette,
    manifest: Option<&padnorm_plugin_api::Manifest>,
) -> Element<'_, Message> {
    let mut capabilities = column![].spacing(12).width(Fill);
    if let Some(manifest) = manifest {
        let capability = |kind, name| {
            detail_row(
                control_text::label(palette, kind).color(palette.text_bright),
                control_text::label(
                    palette,
                    localized_text(name, manifest.default_language.as_deref()),
                ),
            )
        };
        for (kind, item) in manifest.controls() {
            let name = match kind {
                ControlKind::Button => message::plugin_buttons(),
                ControlKind::Stick => message::ui_stick(),
                ControlKind::Trigger => message::ui_trigger(),
            };
            capabilities = capabilities.push(capability(name, &item.name));
        }
        for item in &manifest.themes {
            capabilities =
                capabilities.push(capability(message::settings_interface_theme(), &item.name));
        }
        if PluginCapabilities::of(manifest).is_empty() {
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
    section(palette, message::plugin_capabilities(), capabilities)
}

fn online_source_name(source: &repository::Source) -> &'static str {
    if source.is_official() {
        message::ui_official()
    } else {
        message::ui_third_party()
    }
}

fn integration(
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
    // 在第三个连字符后固定分行，避免不同字符宽度和断词规则改变 GUID 分组。
    let guid = guid.match_indices('-').nth(2).map_or_else(
        || guid.to_owned(),
        |(index, _)| format!("{}\n{}", &guid[..=index], &guid[index + 1..]),
    );
    let metadata = |name, value: String| {
        detail_row(
            control_text::caption(palette, name).color(palette.text_bright),
            control_text::caption(palette, value).color(palette.text_primary),
        )
    };
    let details = column![
        metadata(message::ui_source(), source.to_owned()),
        metadata(message::ui_author(), author.to_owned()),
        metadata(message::plugin_license(), license.to_owned()),
        metadata("GUID", guid),
    ]
    .spacing(12)
    .width(Fill);
    section(palette, message::plugin_integration(), details)
}

fn detail_row<'a>(
    name: control_text::Text<'a>,
    value: control_text::Text<'a>,
) -> Element<'a, Message> {
    row![
        name,
        value
            .width(Fill)
            .wrapping(iced_controls::text::text::Wrapping::WordOrGlyph)
            .align_x(iced_controls::layout::alignment::Horizontal::Right)
    ]
    .spacing(8)
    .width(Fill)
    .into()
}
