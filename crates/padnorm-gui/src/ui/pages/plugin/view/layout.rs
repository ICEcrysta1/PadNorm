//! 插件页标题、操作入口与栏目布局。

use iced_controls::Element;
use iced_controls::button;
use iced_controls::graphics::operation_icon;
use iced_controls::layout as control_layout;
use iced_controls::layout::Fill;
use iced_controls::layout::Pixels;
use iced_controls::layout::column;
use iced_controls::layout::row;
use iced_controls::style::Font;
use iced_controls::style::font;
use iced_controls::text as control_text;
use padnorm_core::plugins::repository;
use padnorm_i18n::message;

use super::super::Message;
use super::super::Page;
use crate::assets::action;
use crate::ui::theme;
use crate::ui::theme::Palette;

impl Page {
    pub(in crate::ui) fn view<'a>(
        &'a self,
        palette: Palette,
        catalog: &'a repository::Catalog,
        refreshing: bool,
    ) -> Element<'a, crate::ui::pages::main::Message> {
        use crate::ui::pages::main::Message as MainMessage;
        let title = row![
            control_text::label(palette, message::ui_plugin())
                .font(Font {
                    weight: font::Weight::Semibold,
                    ..palette.font()
                })
                .size(theme::TITLE_SIZE)
                .line_height(Pixels(theme::TITLE_LINE_HEIGHT))
                .color(palette.text_bright)
                .width(Fill),
            iced_controls::interaction::lock_input(
                refreshing,
                button::view(
                    palette,
                    row![
                        operation_icon(action::REFRESH_CW, 14, palette.text_primary),
                        control_text::label(palette, message::plugin_check_updates())
                    ]
                    .spacing(7)
                    .align_y(iced_controls::layout::Center),
                    button::Tone::Standard,
                )
                .height(38)
                .on_press(MainMessage::RefreshRepositories)
            ),
            iced_controls::interaction::lock_input(
                self.operation.running(),
                button::view(
                    palette,
                    row![
                        operation_icon(action::PLUS, 14, palette.success_foreground),
                        control_text::label(palette, message::plugin_install_file())
                            .color_maybe(None::<iced_controls::style::Color>)
                    ]
                    .spacing(7)
                    .align_y(iced_controls::layout::Center),
                    button::Tone::Success
                )
                .height(38)
                .on_press(MainMessage::Plugin(Message::Install))
            )
        ]
        .spacing(8)
        .align_y(iced_controls::layout::Center);
        let header = column![
            control_text::caption(palette, message::plugin_breadcrumb()),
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
        control_layout::list_panel(palette, content, entries.map(MainMessage::Plugin))
    }
}
