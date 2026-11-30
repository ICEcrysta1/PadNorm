//! 插件页标题、操作入口与栏目布局。

use crate::assets::action;
use crate::i18n::message;
use crate::plugins::repository;
use crate::ui::controls;
use crate::ui::controls::operation_icon;
use crate::ui::theme::Palette;
use crate::ui::theme::{self};
use iced::Element;
use iced::Fill;
use iced::Font;
use iced::Pixels;
use iced::font;
use iced::widget::column;
use iced::widget::row;

use super::super::Message;
use super::super::Page;

impl Page {
    pub(in crate::ui) fn view<'a>(
        &'a self,
        palette: Palette,
        catalog: &'a repository::Catalog,
        refreshing: bool,
    ) -> Element<'a, crate::ui::pages::main_page::Message> {
        use crate::ui::pages::main_page::Message as MainMessage;
        let title = row![
            controls::label(palette, message::ui_plugin())
                .font(Font {
                    weight: font::Weight::Semibold,
                    ..theme::FONT
                })
                .size(24)
                .line_height(Pixels(35.0))
                .color(palette.text_bright)
                .width(Fill),
            controls::lock_input(
                refreshing,
                controls::button(
                    palette,
                    row![
                        operation_icon(action::REFRESH_CW, 14, palette.text_primary),
                        controls::label(palette, message::plugin_check_updates())
                    ]
                    .spacing(7)
                    .align_y(iced::Center),
                    controls::ButtonTone::Standard,
                )
                .height(38)
                .on_press(MainMessage::RefreshRepositories)
            ),
            controls::lock_input(
                self.operation.running(),
                controls::button(
                    palette,
                    row![
                        operation_icon(action::PLUS, 14, palette.success_foreground),
                        controls::label(palette, message::plugin_install_file())
                            .color_maybe(None::<iced::Color>)
                    ]
                    .spacing(7)
                    .align_y(iced::Center),
                    controls::ButtonTone::Success
                )
                .height(38)
                .on_press(MainMessage::Plugin(Message::Install))
            )
        ]
        .spacing(8)
        .align_y(iced::Center);
        let header = column![
            controls::caption(palette, message::plugin_breadcrumb()),
            title
        ]
        .spacing(5);
        // 标题与下方内容保持 20px 留白，内容内部仍沿用 16px。
        let (filters, list) = self.local_view(palette);
        let content = column![header, filters.map(MainMessage::Plugin)].spacing(20);
        let entries: Element<'_, Message> =
            column![list, self.online_view(palette, catalog, refreshing)]
                .spacing(16)
                .into();
        controls::list_panel(palette, content, entries.map(MainMessage::Plugin))
    }
}
