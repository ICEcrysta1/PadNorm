//! 共用的页头、保存操作与设置行。

use std::borrow::Cow;

use iced_controls::Element;
use iced_controls::button;
use iced_controls::graphics::operation_icon;
use iced_controls::input;
use iced_controls::interaction::tooltip;
use iced_controls::layout::Center;
use iced_controls::layout::Fill;
use iced_controls::layout::Padding;
use iced_controls::layout::column;
use iced_controls::layout::container;
use iced_controls::layout::divider;
use iced_controls::layout::responsive;
use iced_controls::layout::row;
use iced_controls::layout::stack;
use iced_controls::style::Color;
use iced_controls::style::Style;
use iced_controls::text as control_text;
use padnorm_i18n::message;

use crate::assets::action;
use crate::ui::app::theme::Palette;

pub(in crate::ui) fn section_style(palette: Palette) -> Style {
    let mut style = Style::from(palette);
    let padding = style.dimensions.section_padding;
    style.dimensions.control_height = style.text_line_height + padding.top + padding.bottom;
    style
}

pub(in crate::ui) fn header<'a, M: 'a>(
    palette: Palette,
    title: impl Into<Cow<'a, str>>,
    actions: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    toolbar(palette, title, None, actions.into())
}

pub(in crate::ui) fn search_header<'a, M: Clone + 'a>(
    palette: Palette,
    title: &'a str,
    placeholder: &'a str,
    value: &'a str,
    on_input: impl Fn(String) -> M + Copy + 'a,
    detail: Option<String>,
    actions: Element<'a, M>,
) -> Element<'a, M> {
    let search = responsive(move |size| {
        let input = input::view(palette, placeholder, value)
            .on_input(on_input)
            .padding(Padding::new(8.0).left(30.0));
        let icon = container(operation_icon(action::SEARCH, 14, palette.text_tertiary)).padding(8);
        let field = container(stack![input, icon]).width(size.width.min(384.0));
        // 窄窗口优先保留搜索输入和操作按钮。
        let status = detail.as_ref().filter(|_| size.width > 392.0).map(|text| {
            container(
                control_text::label(palette, text.clone())
                    .color(palette.text)
                    .wrapping(control_text::text::Wrapping::None),
            )
            .max_width(size.width - 392.0)
            .clip(true)
        });
        row![field, status].align_y(Center).spacing(8).into()
    });
    let height = Style::from(palette).text_line_height + 16.0;
    toolbar(
        palette,
        title,
        Some(container(search).width(Fill).height(height).into()),
        actions,
    )
}

fn toolbar<'a, M: 'a>(
    palette: Palette,
    title: impl Into<Cow<'a, str>>,
    search: Option<Element<'a, M>>,
    actions: Element<'a, M>,
) -> Element<'a, M> {
    let title = container(
        control_text::label(palette, title)
            .color(palette.text_bright)
            .wrapping(control_text::text::Wrapping::None),
    )
    .padding(4)
    .clip(true);
    let line = Style::from(palette).dimensions.divider_thickness;
    let content = if let Some(search) = search {
        row![title, search, actions].spacing(8)
    } else {
        row![title.width(Fill), actions].spacing(12)
    };
    column![
        content
            .align_y(Center)
            .padding(Padding::new(8.0).bottom(8.0 - line)),
        divider(palette),
    ]
    .into()
}

pub(in crate::ui) fn save_actions<'a, M: Clone + 'a>(
    palette: Palette,
    undo: Option<M>,
    redo: Option<M>,
    reload: Option<M>,
    save: Option<M>,
) -> Element<'a, M> {
    let history_button = move |icon, title: &'static str, message: Option<M>| {
        let opacity = if message.is_some() { 1.0_f32 } else { 0.5_f32 };
        tooltip(
            button::view(
                palette,
                operation_icon(icon, 14, palette.text_primary).opacity(opacity),
                button::Tone::Standard,
            )
            .padding(5)
            .on_press_maybe(message),
            control_text::caption(palette, title),
            tooltip::Position::Bottom,
        )
        .padding(8)
        .gap(6)
        .style(move |_| container::Style {
            background: Some(palette.control.into()),
            border: iced_controls::style::Border::default().rounded(palette.radii.control),
            ..container::Style::default()
        })
    };
    row![
        history_button(action::UNDO, message::ui_undo(), undo),
        history_button(action::REDO, message::ui_redo(), redo),
        header_action(
            palette,
            action::ROTATE_CCW,
            palette.text_primary,
            message::ui_reload(),
            button::Tone::Standard,
            reload
        ),
        header_action(
            palette,
            action::CHECK,
            palette.success_foreground,
            message::ui_save_apply(),
            button::Tone::Success,
            save
        ),
    ]
    .spacing(8)
    .align_y(Center)
    .into()
}

pub(in crate::ui) fn setting_rows<'a, M: 'a>(
    items: impl IntoIterator<Item = Element<'a, M>>,
) -> Element<'a, M> {
    column(items)
        .width(Fill)
        .spacing(2)
        .padding(Padding::ZERO.left(8))
        .into()
}

pub(in crate::ui) fn setting_row<'a, M: 'a>(
    palette: Palette,
    title: impl Into<Cow<'a, str>>,
    hint: impl Into<Cow<'a, str>>,
    control: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    container(
        row![
            column![
                control_text::label(palette, title).color(palette.text_bright),
                control_text::caption(palette, hint),
            ]
            .spacing(4)
            .padding([11, 0])
            .width(Fill),
            control.into(),
        ]
        .spacing(12)
        .align_y(Center),
    )
    .padding([0, 8])
    .into()
}

pub(in crate::ui) fn header_action<'a, M: Clone + 'a>(
    palette: Palette,
    icon: &'static [u8],
    color: Color,
    title: &'a str,
    tone: button::Tone,
    message: Option<M>,
) -> button::Button<'a, M> {
    button::view(
        palette,
        row![
            operation_icon(icon, 14, color).opacity(if message.is_some() {
                1.0_f32
            } else {
                0.5_f32
            }),
            control_text::label(palette, title).color_maybe(None::<Color>),
        ]
        .spacing(9)
        .align_y(Center),
        tone,
    )
    .on_press_maybe(message)
}

pub(in crate::ui) fn property_action<'a, M: 'a>(
    palette: Palette,
    icon: &'static [u8],
    color: Color,
    title: &'a str,
    tone: button::Tone,
) -> button::Button<'a, M> {
    button::view(
        palette,
        container(
            row![
                operation_icon(icon, 16, color),
                control_text::label(palette, title).color_maybe(None::<Color>),
            ]
            .spacing(8)
            .align_y(Center),
        )
        .center_x(Fill),
        tone,
    )
    .width(Fill)
    .padding(8)
}

pub(in crate::ui) fn icon_action<'a, M: 'a>(
    palette: Palette,
    icon: &'static [u8],
    hover: Color,
) -> button::Button<'a, M> {
    button::view(palette, operation_icon(icon, 18, None), button::Tone::Text)
        .padding(8)
        .style(move |_, status| {
            let active = matches!(status, button::Status::Hovered | button::Status::Pressed);
            let background = if active { hover } else { palette.control_hover };
            let text_color = if active
                && background.relative_contrast(palette.panel)
                    > background.relative_contrast(palette.text_primary)
            {
                palette.panel
            } else {
                palette.text_primary
            };
            button::Style {
                background: Some(background.into()),
                text_color,
                border: iced_controls::style::Border::default().rounded(8),
                ..button::Style::default()
            }
        })
}
