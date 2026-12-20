//! 两个插件分组共用的筛选、排序和列表行。

use iced_controls::Element;
use iced_controls::button;
use iced_controls::graphics;
use iced_controls::graphics::operation_icon;
use iced_controls::interaction::lock_input;
use iced_controls::layout::Center;
use iced_controls::layout::Fill;
use iced_controls::layout::column;
use iced_controls::layout::container;
use iced_controls::layout::list_entry;
use iced_controls::layout::row;
use iced_controls::popup;
use iced_controls::segmented;
use iced_controls::text::caption;
use iced_controls::text::label;
use iced_controls::toggle;
use padnorm_core::plugins::PluginPhase;
use padnorm_core::plugins::PluginSource;
use padnorm_i18n::display::version;
use padnorm_i18n::message;

use super::super::Message;
use super::super::Page;
use super::super::state::Filter;
use super::super::state::SortOrder;
use super::list::Entry;
use super::list::Origin;
use crate::assets::action;
use crate::assets::navigation;
use crate::ui::app::theme::ICON_SIZE;
use crate::ui::app::theme::POPUP_PADDING;
use crate::ui::app::theme::Palette;
use crate::ui::workspace::icon_action;

impl SortOrder {
    fn label(self) -> &'static str {
        match self {
            Self::Name => message::plugin_sort_name(),
            Self::Time => message::plugin_sort_time(),
            Self::Recent => message::plugin_sort_recent(),
        }
    }
}

impl Page {
    pub(super) fn filters(&self, palette: Palette) -> Element<'_, Message> {
        let filters = [
            (Filter::All, message::ui_all()),
            (Filter::Downloadable, message::plugin_filter_downloadable()),
            (Filter::Enabled, message::plugin_filter_enabled()),
            (Filter::Disabled, message::plugin_filter_disabled()),
        ]
        .map(|(filter, label)| {
            (
                filter == self.filter,
                label.to_owned(),
                Message::Filter(filter),
            )
        });
        row![
            container(segmented::view(palette, filters)).width(Fill),
            sort_menu(palette, self.sort)
        ]
        .align_y(Center)
        .spacing(12)
        .padding(12)
        .into()
    }

    pub(super) fn entry<'a>(&'a self, palette: Palette, item: &Entry<'a>) -> Element<'a, Message> {
        let installed = item.origin.installed();
        let (selected, select, icon) = match item.origin {
            Origin::Online(source, plugin, _) => {
                let release = plugin.release();
                let selected = match &self.online_selected {
                    Some((url, guid)) => url == &source.url && guid == &release.guid,
                    None => installed
                        .is_some_and(|entry| self.selected.as_ref() == Some(&entry.directory)),
                };
                (
                    selected,
                    Message::SelectOnline(source.url.clone(), release.guid.clone()),
                    installed
                        .and_then(|entry| self.logos.get(&entry.directory))
                        .or_else(|| self.online_logos.get(release)),
                )
            }
            Origin::Directory(entry) => (
                self.online_selected.is_none() && self.selected.as_ref() == Some(&entry.directory),
                Message::Select(entry.directory.clone()),
                self.logos.get(&entry.directory),
            ),
        };
        let logo: Element<'_, Message> = if let Some(icon) = icon {
            graphics::Graphic::square(graphics::Icon::Png(icon.clone()), 40).into()
        } else {
            operation_icon(navigation::PLUGIN.as_bytes(), 40, palette.text_bright).into()
        };
        let mut info = column![label(palette, item.name.clone()).color(palette.text_bright)]
            .spacing(4)
            .width(Fill);
        if let Some(entry) = installed
            && !entry.is_registered()
        {
            let failed = message::plugin_load_failed();
            let error = if entry.source == PluginSource::Online
                && entry.manifest.is_some()
                && let Some(directory) = entry.directory.file_name()
            {
                padnorm_i18n::display::detail(failed, directory.to_string_lossy())
            } else {
                failed.to_owned()
            };
            info = info.push(caption(palette, error).color(palette.danger_text));
        } else if installed.is_some_and(|entry| {
            self.registry().plugin_phase(entry, &self.phases) == Some(PluginPhase::Failed)
        }) {
            info = info.push(
                caption(palette, message::plugin_runtime_failed()).color(palette.danger_text),
            );
        } else if !item.description.is_empty() {
            info = info.push(caption(palette, item.description));
        }
        let select = button::view(
            palette,
            row![logo, info].spacing(10).align_y(Center),
            button::Tone::ListEntry,
        )
        .width(Fill)
        .on_press(select);
        let action: Element<'_, Message> = match item.origin {
            Origin::Directory(entry) | Origin::Online(_, _, Some(entry)) => toggle::view(
                palette,
                item.enabled,
                entry
                    .manifest
                    .as_ref()
                    .filter(|_| entry.is_registered())
                    .map(|manifest| Message::Toggle(manifest.guid.clone(), !item.enabled)),
            ),
            Origin::Online(_, plugin, None) => {
                let download = icon_action(palette, action::DOWNLOAD);
                if self.operation.running() {
                    download.into()
                } else {
                    download
                        .on_press_with(move || Message::Download(Box::new(plugin.clone())))
                        .into()
                }
            }
        };
        let version = item
            .version
            .filter(|value| !value.is_empty())
            .map(version)
            .unwrap_or_default();
        let actions = row![
            caption(palette, version).color(if item.has_update {
                palette.warning_text
            } else {
                palette.secondary
            }),
            lock_input(self.operation.running(), action),
        ]
        .padding(8)
        .spacing(16)
        .align_y(Center);
        list_entry(
            palette,
            selected,
            row![select, actions].spacing(10).align_y(Center),
        )
    }
}

fn sort_menu(palette: Palette, current: SortOrder) -> Element<'static, Message> {
    let items = move |opacity| {
        let palette = palette.scale_alpha(opacity);
        let item = |order: SortOrder| {
            button::view(
                palette,
                label(palette, order.label()).color(if order == current {
                    palette.blue_text
                } else {
                    palette.text_primary
                }),
                button::Tone::Menu,
            )
            .width(Fill)
            .padding([8.0, POPUP_PADDING])
            .on_press(Message::Sort(order))
        };
        column![
            item(SortOrder::Name),
            item(SortOrder::Time),
            item(SortOrder::Recent)
        ]
        .spacing(4)
        .width(94)
    };
    popup::panel(
        palette,
        row![
            operation_icon(
                navigation::ARROW_DOWN_WIDE_NARROW,
                ICON_SIZE,
                palette.secondary
            ),
            label(palette, padnorm_i18n::display::sort_label(current.label()))
                .color(palette.secondary),
        ]
        .spacing(8)
        .align_y(Center),
        8,
        true,
        items,
    )
}
