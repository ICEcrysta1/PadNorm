//! 插件详情标题和当前来源可用的管理操作。

use iced_controls::Element;
use iced_controls::button;
use iced_controls::button::Tone;
use iced_controls::interaction::tooltip;
use iced_controls::layout::Fill;
use iced_controls::layout::Shrink;
use iced_controls::layout::column;
use iced_controls::layout::row;
use iced_controls::text::heading;
use iced_controls::text::label;
use iced_controls::text::text::Wrapping;
use padnorm_i18n::message;

use super::super::Message;
use super::components::plugin_icon;
use super::list::Entry;
use super::list::Origin;
use crate::assets::action;
use crate::ui::app::theme::Palette;
use crate::ui::app::theme::SECTION_SPACING;

pub(super) fn view<'a, M: Clone + 'a>(
    palette: Palette,
    item: &Entry<'a>,
    refresh: Option<&M>,
    on_message: fn(Message) -> M,
) -> Element<'a, M> {
    let name = heading(palette, item.name.clone(), 24.0).wrapping(Wrapping::WordOrGlyph);
    let author = [
        item.origin
            .installed()
            .and_then(|entry| entry.manifest.as_ref())
            .map_or("", |manifest| manifest.author.as_str()),
        match item.origin {
            Origin::Online(_, plugin, _) => plugin.listing().author.as_str(),
            Origin::Directory(_) => "",
        },
    ]
    .into_iter()
    .find(|author| !author.is_empty())
    .unwrap_or(message::ui_unspecified());
    let info = column![
        name,
        row![
            label(palette, message::ui_author()).color(palette.foreground_secondary),
            label(palette, author).wrapping(Wrapping::WordOrGlyph),
        ]
        .spacing(6),
        (!item.description.is_empty())
            .then(|| label(palette, item.description).wrapping(Wrapping::WordOrGlyph)),
        actions(palette, item, refresh, on_message),
    ]
    .spacing(8)
    .width(Fill);
    row![plugin_icon(Some(palette.foreground), item.logo, 108), info]
        .spacing(SECTION_SPACING)
        .into()
}

fn actions<'a, M: Clone + 'a>(
    palette: Palette,
    item: &Entry<'a>,
    refresh: Option<&M>,
    on_message: fn(Message) -> M,
) -> Element<'a, M> {
    let button = |icon, title, tone| button::action(palette, icon, title, tone, Shrink);
    let mut actions = row![].spacing(12);
    if let Origin::Online(source, plugin, installed) = item.origin {
        let install = |label| {
            button(action::DOWNLOAD, label, Tone::Success).on_press_with(move || {
                on_message(Message::InstallOnline(
                    source.url.clone(),
                    Box::new(plugin.clone()),
                ))
            })
        };
        actions = if installed.is_none() {
            actions.push(install(message::plugin_install()))
        } else if item.has_update {
            let hint = message::plugin_update_version(&plugin.release().version);
            actions.push(tooltip(palette, install(message::plugin_update()), hint))
        } else {
            actions.push(
                button(
                    action::REFRESH_CW,
                    message::plugin_check_update(),
                    Tone::Success,
                )
                .on_press_maybe(refresh.cloned()),
            )
        };
    }
    if let Some(entry) = item.origin.installed() {
        let (label, tone) = if item.enabled {
            (message::plugin_disable(), Tone::Outline)
        } else {
            (message::plugin_enable(), Tone::Success)
        };
        let mut toggle = button(action::POWER, label, tone);
        if entry.is_registered() {
            let enabled = !item.enabled;
            toggle = toggle.on_press_with(move || {
                on_message(Message::SetEnabled(Box::new(entry.clone()), enabled))
            });
        }
        let mut uninstall = button(action::TRASH, message::plugin_uninstall(), Tone::Danger);
        if entry.identity().is_ok() {
            uninstall = uninstall
                .on_press_with(move || on_message(Message::Uninstall(Box::new(entry.clone()))));
        }
        actions = actions.push(toggle).push(uninstall);
    }
    actions.wrap().into()
}
