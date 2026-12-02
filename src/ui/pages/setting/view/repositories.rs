//! 在线仓库列表、添加入口与来源状态。

use iced_controls::Element;
use iced_controls::button;
use iced_controls::graphics::operation_icon;
use iced_controls::input;
use iced_controls::layout as control_layout;
use iced_controls::layout::Fill;
use iced_controls::layout::Padding;
use iced_controls::layout::Pixels;
use iced_controls::layout::column;
use iced_controls::layout::container;
use iced_controls::layout::row;
use iced_controls::layout::space;
use iced_controls::style::Border;
use iced_controls::style::Color;
use iced_controls::text as control_text;
use iced_controls::toggle;
use padnorm_i18n::message;

use super::super::Message;
use crate::assets::action;
use crate::assets::status;
use crate::plugins::repository::Catalog;
use crate::plugins::repository::Source;
use crate::plugins::repository::Sources;
use crate::ui::theme::Palette;

pub(super) fn view<'a>(
    palette: Palette,
    catalog: &'a Catalog,
    refreshing: bool,
    saved: &Sources,
    draft: &Sources,
    address: &str,
) -> Element<'a, Message> {
    let mut list = column![].width(Fill).push(
        container(control_text::caption(
            palette,
            message::settings_online_repositories(),
        ))
        .padding(Padding {
            bottom: 10.0,
            ..Padding::ZERO
        }),
    );
    for source in draft.list() {
        list = list
            .push(source_row(palette, catalog, refreshing, saved, source))
            .push(control_layout::divider(palette));
    }
    let input = input::view(palette, "https://example.com/online_repo.yaml", address)
        .width(340)
        .size(12)
        .line_height(Pixels(17.0))
        .padding([6.5, 12.0])
        .on_input(Message::Address)
        .on_submit(Message::Add)
        .style(move |theme, status| {
            let mut style = input::style(palette, theme, status);
            style.background = palette.panel.into();
            style.placeholder = palette.text_tertiary;
            style
        });
    let add = row![
        column![
            control_text::label(palette, message::settings_add_repository())
                .line_height(Pixels(19.0)),
            control_text::caption(palette, message::settings_repository_address_hint())
                .line_height(Pixels(16.0)),
        ]
        .spacing(3)
        .width(Fill),
        row![
            input,
            button::view(
                palette,
                column![
                    container(
                        row![
                            // 偶数图标槽让13px SVG落在整像素上，避免30px按钮中半像素采样丢线。
                            container(operation_icon(action::PLUS, 13, palette.success_foreground))
                                .width(14)
                                .height(14),
                            control_text::caption(palette, message::ui_add())
                                .color_maybe(None::<Color>)
                        ]
                        .spacing(6)
                        .align_y(iced_controls::layout::Center)
                    )
                    .padding([0, 14]),
                    // 零高占位保留100px最小宽度，文字行仍可按内容撑宽。
                    space().width(100),
                ]
                .align_x(iced_controls::layout::Center),
                button::Tone::Success,
            )
            .height(30)
            .padding([6.5, 0.0])
            .on_press(Message::Add),
        ]
        .spacing(8)
        .align_y(iced_controls::layout::Center),
    ]
    .spacing(12)
    .align_y(iced_controls::layout::Center);
    list = list
        .push(container(add).padding(12))
        .push(control_layout::divider(palette))
        .push(
            container(
                row![
                    operation_icon(status::SHIELD_ALERT, 13, palette.warning),
                    control_text::caption(palette, message::settings_repository_warning())
                        .width(Fill),
                ]
                .spacing(8)
                .align_y(iced_controls::layout::Center),
            )
            .padding(Padding {
                top: 10.0,
                right: 12.0,
                bottom: 4.0,
                left: 12.0,
            }),
        );
    list.into()
}

fn source_row(
    palette: Palette,
    catalog: &Catalog,
    refreshing: bool,
    saved: &Sources,
    source: Source,
) -> Element<'static, Message> {
    let official = source.is_official();
    let index = catalog.indexes.iter().find(|index| index.source == source);
    let applied = saved.list().contains(&source);
    let detail = if !applied {
        message::settings_pending_apply().to_owned()
    } else if !source.enabled {
        message::plugin_disabled().to_owned()
    } else if let Some(index) = index {
        if index.error.is_some() {
            if index.fetched_at.is_some() {
                message::plugin_previous_count(&(index.plugins.len()))
            } else {
                message::plugin_fetch_failed().to_owned()
            }
        } else if official {
            message::plugin_count(&(index.plugins.len()))
        } else {
            message::plugin_index_updated(
                &(padnorm_i18n::display::elapsed(
                    crate::plugins::repository::unix_seconds()
                        .saturating_sub(index.fetched_at.unwrap_or_default()),
                )),
            )
        }
    } else if refreshing {
        message::ui_reading().to_owned()
    } else {
        message::ui_unread().to_owned()
    };
    let name = if official {
        message::plugin_official_repository().to_owned()
    } else {
        source
            .url
            .parse::<ureq::http::Uri>()
            .ok()
            .and_then(|uri| uri.host().map(str::to_owned))
            .unwrap_or_else(|| message::plugin_third_party_repository().into())
    };
    let description = column![
        control_text::label(palette, name).line_height(Pixels(19.0)),
        control_text::caption(palette, padnorm_i18n::display::detail(&source.url, detail))
            .line_height(Pixels(16.0)),
    ]
    .spacing(3)
    .width(Fill);
    let actions: Element<'_, Message> = if official {
        container(
            row![
                operation_icon(status::SHIELD_CHECK, 12, palette.blue_text),
                control_text::caption(palette, message::ui_official()).color(palette.blue_text),
            ]
            .spacing(6)
            .align_y(iced_controls::layout::Center),
        )
        .width(100)
        .height(30)
        .padding([5, 9])
        .align_x(iced_controls::layout::Center)
        .align_y(iced_controls::layout::Center)
        .style(move |_| container::Style {
            background: Some(palette.accent_background.into()),
            border: Border {
                radius: 6.0.into(),
                ..Border::default()
            },
            ..container::Style::default()
        })
        .into()
    } else {
        row![
            toggle::view(
                palette,
                source.enabled,
                Some(Message::Toggle(source.url.clone(), !source.enabled))
            ),
            space().width(Fill),
            button::view(
                palette,
                container(operation_icon(action::TRASH, 13, palette.text)).center(30),
                button::Tone::Outline
            )
            .width(30)
            .height(30)
            .padding(0)
            .on_press(Message::Remove(source.url.clone())),
        ]
        .width(100)
        .align_y(iced_controls::layout::Center)
        .into()
    };
    container(
        row![description, actions]
            .spacing(12)
            .align_y(iced_controls::layout::Center),
    )
    .padding(12)
    .into()
}
