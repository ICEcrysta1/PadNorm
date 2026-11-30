//! 设置页标题、操作入口、状态和分区布局。

use iced::Border;
use iced::Color;
use iced::Element;
use iced::Fill;
use iced::Font;
use iced::Pixels;
use iced::font;
use iced::widget::column;
use iced::widget::container;
use iced::widget::row;

use crate::assets::action;
use crate::assets::navigation;
use crate::i18n::message;
use crate::plugins::repository::Catalog;
use crate::ui::controls;
use crate::ui::controls::operation_icon;
use crate::ui::theme;
use crate::ui::theme::Palette;

use super::super::Message;
use super::super::Page;
use super::super::state::Work;
use super::appearance;
use super::mappings;
use super::repositories;

impl Page {
    pub(in crate::ui) fn view<'a>(
        &'a self,
        palette: Palette,
        catalog: &'a Catalog,
        refreshing: bool,
        registry: &crate::plugins::Registry,
    ) -> Element<'a, Message> {
        let title = row![
            controls::label(palette, message::settings_title())
                .font(Font {
                    weight: font::Weight::Semibold,
                    ..theme::FONT
                })
                .size(24)
                .line_height(Pixels(35.0))
                .color(palette.text_bright)
                .width(Fill),
            controls::button(
                palette,
                row![
                    operation_icon(action::ROTATE_CCW, 14, palette.text_primary),
                    controls::label(palette, message::ui_reload())
                ]
                .spacing(7)
                .align_y(iced::Center),
                controls::ButtonTone::Standard,
            )
            .height(38)
            .on_press(Message::Reload),
            controls::button(
                palette,
                row![
                    operation_icon(action::CHECK, 14, palette.success_foreground),
                    controls::label(palette, message::ui_save_apply()).color_maybe(None::<Color>)
                ]
                .spacing(7)
                .align_y(iced::Center),
                controls::ButtonTone::Success,
            )
            .height(38)
            .on_press(Message::Save),
        ]
        .spacing(8)
        .align_y(iced::Center);
        let header = column![
            controls::caption(palette, message::settings_breadcrumb()),
            title
        ]
        .spacing(5);
        let work = self.preference_work();
        let (status, color) = match work {
            Some(Work::Save) => (message::ui_saving(), palette.warning_text),
            Some(Work::Reload) => (message::settings_status_reloading(), palette.warning_text),
            None if self.draft_changed() => {
                (message::settings_status_dirty(), palette.warning_text)
            }
            None if refreshing => (message::settings_status_loading_sources(), palette.curve),
            None => (message::settings_status_synced(), palette.success_text),
        };
        let status = container(
            row![
                row![
                    operation_icon(navigation::LAYERS, 14, palette.curve),
                    controls::label(palette, message::settings_global_configuration())
                        .color(palette.text_bright)
                ]
                .spacing(9)
                .align_y(iced::Center)
                .width(Fill),
                controls::caption(palette, crate::i18n::display::status_with_bullet(status))
                    .color(color),
                controls::button(
                    palette,
                    controls::caption(palette, message::ui_defaults()),
                    controls::ButtonTone::Text
                )
                .on_press(Message::Defaults),
            ]
            .spacing(10)
            .align_y(iced::Center),
        )
        .padding(12)
        .style(move |_| container::Style {
            background: Some(palette.control.into()),
            border: Border {
                radius: 6.0.into(),
                ..Border::default()
            },
            ..container::Style::default()
        });
        let repositories = repositories::view(
            palette,
            catalog,
            refreshing,
            self.sources(),
            &self.draft,
            &self.address,
        );
        let mappings = mappings::view(palette, self.draft_restore_mapping, &self.draft_mappings);
        let appearance = appearance::view(
            palette,
            registry,
            self.draft_language,
            self.draft_theme.as_ref(),
        );
        let list = column![repositories, mappings, appearance].spacing(20);
        let content = column![header, status].spacing(20);
        let locked = work.is_some();
        controls::list_panel(
            palette,
            controls::lock_input(locked, content),
            controls::lock_input(locked, list),
        )
    }
}
