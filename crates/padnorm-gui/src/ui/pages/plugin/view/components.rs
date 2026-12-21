//! 两个插件分组共用的筛选、排序和列表行。

use iced_controls::Element;
use iced_controls::button;
use iced_controls::graphics;
use iced_controls::graphics::operation_icon;
use iced_controls::layout::Fill;
use iced_controls::layout::Padding;
use iced_controls::layout::column;
use iced_controls::layout::container;
use iced_controls::layout::divider;
use iced_controls::popup;
use iced_controls::render::image;
use iced_controls::style::Color;
use iced_controls::text::caption;
use padnorm_core::plugins::PluginPhase;
use padnorm_core::plugins::PluginSource;
use padnorm_i18n::message;

use super::super::Message;
use super::super::Page;
use super::super::state::Filter;
use super::super::state::SortOrder;
use super::list::Entry;
use super::list::Origin;
use crate::assets::action;
use crate::assets::navigation;
use crate::ui::app::theme::ITEM_SPACING;
use crate::ui::app::theme::PANEL_PADDING;
use crate::ui::app::theme::Palette;
use crate::ui::workspace::search_field;

pub(super) fn plugin_icon(
    foreground: Option<Color>,
    logo: Option<&image::Handle>,
    size: u32,
) -> graphics::Graphic {
    if let Some(icon) = logo {
        graphics::Graphic::square(graphics::Icon::Png(icon.clone()), size)
    } else {
        operation_icon(navigation::PLUGIN.as_bytes(), size, foreground)
    }
}

impl Page {
    pub(super) fn filters(&self, palette: Palette) -> Element<'_, Message> {
        let menu = popup::panel(
            palette,
            button::icon(palette, action::FUNNEL),
            true,
            move |opacity| self.filter_menu(palette.scale_alpha(opacity)),
        );
        container(search_field(
            palette,
            message::plugin_search(),
            &self.search,
            Message::Search,
            Some(menu),
        ))
        .padding(Padding::new(PANEL_PADDING).bottom(0))
        .width(Fill)
        .into()
    }

    fn filter_menu(&self, palette: Palette) -> Element<'static, Message> {
        let item = |title: String, selected, message| {
            let tone = if selected {
                button::MenuTone::Selected
            } else {
                button::MenuTone::Normal
            };
            button::menu_item(palette, None, title, tone).on_press(message)
        };
        let mut menu = column![].spacing(ITEM_SPACING).width(208);
        for (filter, title) in [
            (Filter::All, message::ui_all()),
            (Filter::Downloadable, message::plugin_filter_downloadable()),
            (Filter::Enabled, message::plugin_filter_enabled()),
            (Filter::Disabled, message::plugin_filter_disabled()),
        ] {
            menu = menu.push(item(
                title.to_owned(),
                filter == self.filter,
                Message::Filter(filter),
            ));
        }
        menu = menu.push(divider(palette, palette.outline_secondary));
        for (order, title) in [
            (SortOrder::Name, message::plugin_sort_name()),
            (SortOrder::Time, message::plugin_sort_time()),
            (SortOrder::Recent, message::plugin_sort_recent()),
        ] {
            menu = menu.push(item(
                message::plugin_sort_label(&title),
                order == self.sort,
                Message::Sort(order),
            ));
        }
        menu.into()
    }

    pub(super) fn entry<'a>(&'a self, palette: Palette, item: &Entry<'a>) -> Element<'a, Message> {
        let installed = item.origin.installed();
        let hint = if let Some(entry) = installed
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
            caption(palette, error).color(palette.danger_text)
        } else if installed.is_some_and(|entry| {
            self.registry().plugin_phase(entry, &self.phases) == Some(PluginPhase::Failed)
        }) {
            caption(palette, message::plugin_runtime_failed()).color(palette.danger_text)
        } else {
            caption(palette, item.description)
        };
        let download = if let Origin::Online(_, plugin, None) = item.origin {
            let button = button::icon(palette, action::DOWNLOAD);
            Some(if self.operation.running() {
                button
            } else {
                button.on_press_with(move || Message::InstallOnline(Box::new(plugin.clone())))
            })
        } else {
            None
        };
        button::icon_entry(
            palette,
            self.is_selected(item),
            plugin_icon(None, item.logo, 40),
            item.name.clone(),
            hint,
            download.map(Into::into),
        )
        .on_press(Message::Select(item.selection()))
        .into()
    }
}
