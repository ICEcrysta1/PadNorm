//! 本地和在线插件库共用的图标、搜索和排序控件。

use iced::Element;
use iced::Fill;
use iced::Pixels;
use iced::widget::column;
use iced::widget::row;

use super::super::Message;
use super::super::Page;
use super::super::state::Filter;
use super::super::state::SortOrder;
use crate::assets::navigation;
use crate::i18n::message;
use crate::plugins::PluginEntry;
use crate::ui::controls;
use crate::ui::controls::PngHandle;
use crate::ui::controls::operation_icon;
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

impl Page {
    pub(super) fn logo(
        &self,
        palette: Palette,
        entry: &PluginEntry,
        size: u32,
    ) -> Element<'static, Message> {
        let color = if self.enabled(entry) || self.selected.as_ref() == Some(&entry.directory) {
            palette.curve
        } else {
            palette.text
        };
        plugin_logo(self.logos.get(&entry.directory), size, color)
    }
}

pub(super) fn plugin_logo(
    handle: Option<&PngHandle>,
    size: u32,
    color: iced::Color,
) -> Element<'static, Message> {
    if let Some(handle) = handle {
        controls::Graphic::square(controls::Icon::Png(handle.handle.clone()), size).into()
    } else {
        operation_icon(navigation::PLUGIN.as_bytes(), size, color).into()
    }
}

pub(super) fn sort_menu(
    palette: Palette,
    current: SortOrder,
    on_select: fn(SortOrder) -> Message,
) -> Element<'static, Message> {
    let trigger = controls::button(
        palette,
        row![
            operation_icon(navigation::ARROW_DOWN_WIDE_NARROW, 16, palette.axis),
            controls::caption(palette, format!("· {}", current.label())),
        ]
        .spacing(6)
        .align_y(iced::Center),
        controls::ButtonTone::Text,
    )
    .padding(6)
    .on_press(());
    let item = |order: SortOrder| {
        controls::button(
            palette,
            controls::label(palette, order.label()).color(if order == current {
                palette.blue_text
            } else {
                palette.text_primary
            }),
            controls::ButtonTone::Menu,
        )
        .width(Fill)
        .padding([8.0, controls::POPUP_PADDING])
        .on_press(on_select(order))
    };
    controls::popup_panel(
        palette,
        trigger,
        column![
            item(SortOrder::Name),
            item(SortOrder::Time),
            item(SortOrder::Recent),
        ]
        .spacing(4)
        .width(94),
    )
}

pub(super) fn search_input(
    palette: Palette,
    value: &str,
    width: f32,
    on_input: fn(String) -> Message,
) -> iced::widget::TextInput<'_, Message> {
    controls::input(palette, message::plugin_search(), value)
        .width((width - 24.0).min(384.0))
        .size(12)
        .line_height(Pixels(17.0))
        .padding([6.5, 12.0])
        .on_input(on_input)
        .style(move |theme, status| {
            let mut style = controls::input_style(palette, theme, status);
            style.background = palette.panel.into();
            style.placeholder = palette.text_tertiary;
            style
        })
}

pub(super) fn matches_search(name: &str, id: Option<&str>, query: &str) -> bool {
    query.is_empty()
        || name.to_lowercase().contains(query)
        || id.is_some_and(|id| id.to_lowercase().contains(query))
}
