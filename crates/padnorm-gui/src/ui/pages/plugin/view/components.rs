//! 本地和在线插件库共用的图标、分组标题、搜索和排序控件。

use iced_controls::Element;
use iced_controls::button;
use iced_controls::graphics;
use iced_controls::graphics::operation_icon;
use iced_controls::input;
use iced_controls::layout::Container;
use iced_controls::layout::Fill;
use iced_controls::layout::Padding;
use iced_controls::layout::Pixels;
use iced_controls::layout::column;
use iced_controls::layout::container;
use iced_controls::layout::row;
use iced_controls::popup;
use iced_controls::render::image;
use iced_controls::style::DEFAULT_POPUP_PADDING;
use iced_controls::text as control_text;
use padnorm_core::plugins::PluginEntry;
use padnorm_i18n::display::detail;
use padnorm_i18n::message;

use super::super::Message;
use super::super::Page;
use super::super::state::Filter;
use super::super::state::SortOrder;
use crate::assets::navigation;
use crate::ui::theme;
use crate::ui::theme::Palette;

impl std::fmt::Display for Filter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::All => message::plugin_filter_all(),
            Self::Enabled => message::plugin_filter_enabled(),
            Self::Disabled => message::plugin_filter_disabled(),
            Self::Updates => message::plugin_filter_updates(),
        })
    }
}

impl SortOrder {
    fn label(self) -> &'static str {
        match self {
            Self::Name => message::plugin_sort_name(),
            Self::Time => message::plugin_sort_time(),
            Self::Recent => message::plugin_sort_recent(),
        }
    }
}

pub(super) fn group_heading(
    palette: Palette,
    enabled: bool,
    count: usize,
) -> Element<'static, Message> {
    let filter = if enabled {
        Filter::Enabled
    } else {
        Filter::Disabled
    };
    container(control_text::caption(palette, detail(filter, count)))
        .padding(Padding {
            top: 0.0,
            right: 12.0,
            bottom: 12.0,
            left: 12.0,
        })
        .into()
}

impl Page {
    pub(super) fn logo(
        &self,
        palette: Palette,
        entry: &PluginEntry,
        size: u32,
    ) -> Element<'static, Message> {
        let color = if self.registry().entry_enabled(entry) || self.selected.as_ref() == Some(&entry.directory) {
            palette.curve
        } else {
            palette.text
        };
        plugin_logo(self.logos.get(&entry.directory), size, color)
    }
}

pub(super) fn plugin_logo(
    handle: Option<&image::Handle>,
    size: u32,
    color: iced_controls::style::Color,
) -> Element<'static, Message> {
    if let Some(handle) = handle {
        graphics::Graphic::square(graphics::Icon::Png(handle.clone()), size).into()
    } else {
        operation_icon(navigation::PLUGIN.as_bytes(), size, color).into()
    }
}

pub(super) fn sort_menu(
    palette: Palette,
    current: SortOrder,
    on_select: fn(SortOrder) -> Message,
) -> Element<'static, Message> {
    let items = move |opacity| {
        let palette = palette.scale_alpha(opacity);
        let item = |order: SortOrder| {
            button::view(
                palette,
                control_text::label(palette, order.label()).color(if order == current {
                    palette.blue_text
                } else {
                    palette.text_primary
                }),
                button::Tone::Menu,
            )
            .width(Fill)
            .padding([8.0, DEFAULT_POPUP_PADDING])
            .on_press(on_select(order))
        };
        column![
            item(SortOrder::Name),
            item(SortOrder::Time),
            item(SortOrder::Recent),
        ]
        .spacing(4)
        .width(94)
    };
    popup::panel(
        palette,
        row![
            operation_icon(navigation::ARROW_DOWN_WIDE_NARROW, 16, palette.axis),
            control_text::caption(palette, padnorm_i18n::display::sort_label(current.label())),
        ]
        .spacing(6)
        .align_y(iced_controls::layout::Center),
        6,
        true,
        items,
    )
}

pub(super) fn search_input(
    palette: Palette,
    value: &str,
    on_input: fn(String) -> Message,
) -> Container<'_, Message> {
    let input = input::view(palette, message::plugin_search(), value)
        .width(384)
        .size(theme::CAPTION_SIZE)
        .line_height(Pixels(theme::CAPTION_LINE_HEIGHT))
        .padding([6.5, 12.0])
        .on_input(on_input)
        .style(move |theme, status| {
            let mut style = input::style(palette, theme, status);
            style.background = palette.panel.into();
            style
        });
    container(input).width(Fill)
}

pub(super) fn matches_search(name: &str, id: Option<&str>, query: &str) -> bool {
    query.is_empty()
        || name.to_lowercase().contains(query)
        || id.is_some_and(|id| id.to_lowercase().contains(query))
}
