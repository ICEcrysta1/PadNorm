//! 根据选中项展示已安装插件配置或在线预览，共用集成信息和能力声明。

use std::borrow::Cow;

use iced_controls::Element;
use iced_controls::graphics::operation_icon;
use iced_controls::interaction::lock_input;
use iced_controls::layout as control_layout;
use iced_controls::layout::Fill;
use iced_controls::layout::Padding;
use iced_controls::layout::column;
use iced_controls::layout::container;
use iced_controls::layout::list_panel;
use iced_controls::layout::row;
use iced_controls::style::Style;
use iced_controls::text as control_text;
use iced_controls::text::text::Wrapping;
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
use super::list::Entry;
use super::list::Origin;
use super::title;
use crate::assets::status;
use crate::ui::app::theme::ICON_SIZE;
use crate::ui::app::theme::PANEL_PADDING;
use crate::ui::app::theme::Palette;
use crate::ui::app::theme::SECTION_SPACING;
use crate::ui::workspace::PROPERTY_INDENT;
use crate::ui::workspace::localized_text;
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
        Some(plugin_form(
            palette,
            None,
            &configuration.fields,
            manifest.default_language.as_deref(),
            self.device,
            |index, control| Message::Configure(entry.directory.clone(), index, control),
        ))
    }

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
        let (manifest, pending) = match item.origin {
            Origin::Online(_, plugin, None) => (plugin.manifest(), plugin.is_preview_pending()),
            _ => (installed.and_then(|entry| entry.manifest.as_deref()), false),
        };
        let capabilities = if pending {
            section(
                palette,
                message::plugin_capabilities(),
                control_text::caption(palette, message::ui_reading()),
            )
        } else {
            capabilities(palette, manifest)
        };
        let configuration = installed
            .filter(|entry| entry.is_registered())
            .and_then(|entry| self.configuration_view(palette, entry))
            .map(|form| section(palette, message::plugin_configuration(), form));
        let details: Element<'_, Message> = column![
            integration(palette, item, manifest),
            capabilities,
            installed.map(|entry| self.integration_status(palette, entry)),
            configuration,
        ]
        .spacing(SECTION_SPACING)
        .padding(Padding::ZERO.top(SECTION_SPACING))
        .width(Fill)
        .into();
        let header = column![
            title::view(palette, item, refresh, on_message),
            control_layout::divider(Style {
                outline: palette.control_outline,
                ..palette.into()
            }),
        ]
        .spacing(SECTION_SPACING)
        .padding(Padding::new(PANEL_PADDING).bottom(0));
        let locked = self.operation.running();
        list_panel(
            palette,
            Some(lock_input(locked, header)),
            lock_input(locked, details.map(on_message)),
        )
    }

    fn integration_status<'a>(
        &'a self,
        palette: Palette,
        entry: &'a PluginEntry,
    ) -> Element<'a, Message> {
        let manifest = entry.manifest.as_deref();
        let registered = manifest.filter(|_| entry.is_registered());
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
        section(palette, message::plugin_integration_status(), state)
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
                palette,
                kind,
                localized_text(name, manifest.default_language.as_deref()),
                Wrapping::WordOrGlyph,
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

fn integration<'a>(
    palette: Palette,
    item: &Entry<'a>,
    manifest: Option<&'a padnorm_plugin_api::Manifest>,
) -> Element<'a, Message> {
    let license = manifest.map_or("", |item| item.license.as_str());
    let (source, licenses) = match item.origin {
        Origin::Directory(entry) => (
            match entry.source {
                PluginSource::Offline => message::ui_local(),
                PluginSource::Online => message::ui_online(),
            },
            [license, ""],
        ),
        Origin::Online(source, plugin, installed) => {
            let listing = plugin.listing().license.as_str();
            let licenses = if installed.is_some() {
                [license, listing]
            } else {
                [listing, license]
            };
            (online_source_name(source), licenses)
        }
    };
    let guid = item.guid.unwrap_or(message::ui_unreadable());
    let license = licenses
        .into_iter()
        .find(|license| !license.trim().is_empty())
        .unwrap_or(message::plugin_license_reserved());
    // 在第三个连字符后固定分行，避免不同字符宽度和断词规则改变 GUID 分组。
    let guid = guid.match_indices('-').nth(2).map_or_else(
        || guid.to_owned(),
        |(index, _)| format!("{}\n{}", &guid[..=index], &guid[index + 1..]),
    );
    let version = item
        .version
        .filter(|value| !value.trim().is_empty())
        .map(|value| detail_row(palette, message::plugin_version(), value, Wrapping::None));
    let details = column![
        version,
        detail_row(palette, message::ui_source(), source, Wrapping::WordOrGlyph),
        detail_row(
            palette,
            message::plugin_license(),
            license,
            Wrapping::WordOrGlyph
        ),
        detail_row(palette, "GUID", guid, Wrapping::WordOrGlyph),
    ]
    .spacing(12)
    .width(Fill);
    section(palette, message::plugin_integration(), details)
}

fn detail_row<'a>(
    palette: Palette,
    name: &'a str,
    value: impl Into<Cow<'a, str>>,
    wrapping: Wrapping,
) -> Element<'a, Message> {
    row![
        control_text::label(palette, name).color(palette.text_bright),
        control_text::label(palette, value)
            .width(Fill)
            .wrapping(wrapping)
            .align_x(iced_controls::layout::alignment::Horizontal::Right)
    ]
    .spacing(8)
    .width(Fill)
    .into()
}
