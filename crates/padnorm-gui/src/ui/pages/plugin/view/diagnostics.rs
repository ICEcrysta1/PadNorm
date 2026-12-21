//! 仅在有运行状态或诊断时补充当前插件的提示。

use std::borrow::Cow;

use iced_controls::Element;
use iced_controls::graphics::operation_icon;
use iced_controls::layout::Fill;
use iced_controls::layout::column;
use iced_controls::layout::row;
use iced_controls::text as control_text;
use iced_controls::text::text::Wrapping;
use padnorm_core::plugins::DiagnosticLevel;
use padnorm_core::plugins::PluginEntry;
use padnorm_core::plugins::PluginPhase;
use padnorm_i18n::message;
use padnorm_message::Text;

use super::super::Message;
use super::super::Page;
use crate::assets::status;
use crate::ui::app::theme::ICON_SIZE;
use crate::ui::app::theme::Palette;
use crate::ui::workspace::PROPERTY_INDENT;

impl Page {
    pub(super) fn diagnostics_view<'a>(
        &'a self,
        palette: Palette,
        entry: &'a PluginEntry,
    ) -> Option<Element<'a, Message>> {
        let status = match self.registry().plugin_phase(entry, &self.phases) {
            Some(PluginPhase::Disabled) => {
                Some((message::plugin_disabled(), palette.foreground_secondary))
            }
            Some(PluginPhase::WaitingForGamepad) => Some((
                message::plugin_waiting_gamepad(),
                palette.foreground_secondary,
            )),
            Some(PluginPhase::Running) => Some((message::plugin_running(), palette.success_text)),
            Some(PluginPhase::Starting) => {
                Some((message::plugin_starting(), palette.foreground_secondary))
            }
            // 失败原因由下方同一份分级诊断渲染，避免与运行状态重复。
            Some(PluginPhase::Failed) | None => None,
        };
        let mut diagnostics: Vec<_> = entry
            .diagnostics
            .iter()
            .chain(
                self.local
                    .diagnostics
                    .get(&entry.directory)
                    .into_iter()
                    .flatten(),
            )
            .collect();
        if let Some(manifest) = entry.manifest.as_ref().filter(|_| entry.is_registered()) {
            for diagnostic in &self.diagnostics {
                if diagnostic.plugin.as_ref() == Some(&manifest.guid)
                    && !diagnostics.contains(&diagnostic)
                {
                    diagnostics.push(diagnostic);
                }
            }
        }
        if status.is_none() && diagnostics.is_empty() {
            return None;
        }
        let mut state =
            column![status.map(|(text, color)| control_text::caption(palette, text).color(color))]
                .spacing(12)
                .padding(PROPERTY_INDENT)
                .width(Fill);
        for diagnostic in diagnostics {
            let text = control_text::caption(palette, diagnostic_text(&diagnostic.message))
                .wrapping(Wrapping::WordOrGlyph);
            let message: Element<'_, Message> = match diagnostic.level {
                DiagnosticLevel::Warning => text.color(palette.warning).into(),
                DiagnosticLevel::Error => row![
                    operation_icon(status::CIRCLE_X, ICON_SIZE, palette.danger_icon),
                    text.color(palette.danger_text).width(Fill),
                ]
                .spacing(8)
                .align_y(iced_controls::layout::Center)
                .into(),
            };
            state = state.push(message);
        }
        Some(state.into())
    }
}

// 标题已标明当前插件，完整路径和内部标识保留在原始诊断中。
fn diagnostic_text(text: &Text) -> Cow<'_, str> {
    let detail = match text {
        Text::message_context { message, .. } => message.as_ref(),
        _ => text,
    };
    match detail {
        Text::err_plugin_guid_occupied { .. }
        | Text::err_plugin_guid_sources { .. }
        | Text::err_plugin_duplicate_guid { .. } => message::plugin_duplicate_installation().into(),
        Text::err_plugin_invalid_guid { .. } => message::err_plugin_invalid_manifest().into(),
        _ => padnorm_i18n::render(detail),
    }
}
