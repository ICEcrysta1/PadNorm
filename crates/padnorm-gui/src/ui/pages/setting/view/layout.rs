//! 设置页标题、操作入口、状态和分区布局，以及映射和设置共用的选项行。

use std::borrow::Cow;

use iced_controls::Element;
use iced_controls::button;
use iced_controls::graphics::operation_icon;
use iced_controls::layout as control_layout;
use iced_controls::layout::Fill;
use iced_controls::layout::Pixels;
use iced_controls::layout::column;
use iced_controls::layout::container;
use iced_controls::layout::row;
use iced_controls::style::Border;
use iced_controls::style::Color;
use iced_controls::style::Font;
use iced_controls::style::font;
use iced_controls::text as control_text;
use padnorm_core::plugins::repository::Catalog;
use padnorm_i18n::message;

use super::super::Message;
use super::super::Page;
use super::super::state::Work;
use super::appearance;
use super::mappings;
use super::repositories;
use crate::assets::action;
use crate::assets::navigation;
use crate::ui::theme;
use crate::ui::theme::Palette;

pub(in crate::ui::pages) fn setting_row<'a, M: 'a>(
    palette: Palette,
    title: impl Into<Cow<'a, str>>,
    hint: impl Into<Cow<'a, str>>,
    control: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    container(
        row![
            column![
                control_text::label(palette, title).line_height(Pixels(19.0)),
                control_text::caption(palette, hint).line_height(Pixels(16.0)),
            ]
            .spacing(3)
            .width(Fill),
            control.into(),
        ]
        .spacing(12)
        .align_y(iced_controls::layout::Center),
    )
    .padding(12)
    .into()
}

impl Page {
    pub(in crate::ui) fn view<'a>(
        &'a self,
        palette: Palette,
        catalog: &'a Catalog,
        refreshing: bool,
        registry: &padnorm_core::plugins::Registry,
    ) -> Element<'a, Message> {
        let title = row![
            control_text::label(palette, message::settings_title())
                .font(Font {
                    weight: font::Weight::Semibold,
                    ..palette.font()
                })
                .size(theme::TITLE_SIZE)
                .line_height(Pixels(theme::TITLE_LINE_HEIGHT))
                .color(palette.text_bright)
                .width(Fill),
            button::view(
                palette,
                row![
                    operation_icon(action::ROTATE_CCW, 14, palette.text_primary),
                    control_text::label(palette, message::ui_reload())
                ]
                .spacing(7)
                .align_y(iced_controls::layout::Center),
                button::Tone::Standard,
            )
            .height(38)
            .on_press(Message::Reload),
            button::view(
                palette,
                row![
                    operation_icon(action::CHECK, 14, palette.success_foreground),
                    control_text::label(palette, message::ui_save_apply())
                        .color_maybe(None::<Color>)
                ]
                .spacing(7)
                .align_y(iced_controls::layout::Center),
                button::Tone::Success,
            )
            .height(38)
            .on_press(Message::Save),
        ]
        .spacing(8)
        .align_y(iced_controls::layout::Center);
        let header = column![
            control_text::caption(palette, message::settings_breadcrumb()),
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
                    control_text::label(palette, message::settings_global_configuration())
                        .color(palette.text_bright)
                ]
                .spacing(9)
                .align_y(iced_controls::layout::Center)
                .width(Fill),
                control_text::caption(palette, padnorm_i18n::display::status_with_bullet(status))
                    .color(color),
                button::view(
                    palette,
                    control_text::caption(palette, message::ui_defaults()),
                    button::Tone::Text
                )
                .on_press(Message::Defaults),
            ]
            .spacing(10)
            .align_y(iced_controls::layout::Center),
        )
        .padding(12)
        .style(move |_| container::Style {
            background: Some(palette.control.into()),
            border: Border {
                radius: palette.radii.card.into(),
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
            self.draft_font.as_deref(),
        );
        let list = column![repositories, mappings, appearance].spacing(20);
        let content = column![header, status].spacing(20);
        let locked = work.is_some();
        control_layout::list_panel(
            palette,
            iced_controls::interaction::lock_input(locked, content),
            iced_controls::interaction::lock_input(locked, list),
        )
    }
}
