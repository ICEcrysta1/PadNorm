//! 共用的页头、保存操作与属性行。

use std::borrow::Cow;

use iced_controls::Element;
use iced_controls::button;
use iced_controls::graphics::operation_icon;
use iced_controls::input;
use iced_controls::layout::Center;
use iced_controls::layout::Fill;
use iced_controls::layout::Length;
use iced_controls::layout::Padding;
use iced_controls::layout::Shrink;
use iced_controls::layout::column;
use iced_controls::layout::container;
use iced_controls::layout::divider;
use iced_controls::layout::row;
use iced_controls::layout::stack;
use iced_controls::style::Color;
use iced_controls::style::Style;
use iced_controls::text as control_text;
use padnorm_i18n::message;

use crate::assets::action;
use crate::ui::app::theme::ICON_SIZE;
use crate::ui::app::theme::Palette;
use crate::ui::app::theme::SECTION_SPACING;

pub(in crate::ui) const PROPERTY_INDENT: Padding = Padding {
    left: 8.0,
    ..Padding::ZERO
};

pub(in crate::ui) fn section_style(palette: Palette) -> Style {
    Style {
        background: palette.panel,
        ..palette.into()
    }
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
    on_input: impl Fn(String) -> M + 'a,
    detail: Option<String>,
    actions: Element<'a, M>,
) -> Element<'a, M> {
    let dimensions = Style::from(palette).dimensions;
    let padding = dimensions.input_padding;
    let input = input::view(palette, placeholder, value, |input| {
        input
            .on_input(on_input)
            .padding(padding.left(padding.left * 2.0 + ICON_SIZE as f32))
    });
    let icon = container(operation_icon(action::SEARCH, ICON_SIZE, palette.secondary))
        .padding(padding.left);
    let field = container(stack![input, icon]).width(384);
    let status = detail.map(|text| {
        container(
            control_text::label(palette, text)
                .color(palette.secondary)
                .wrapping(control_text::text::Wrapping::None),
        )
        .width(Fill)
        .center_y(dimensions.control_height)
        .padding(Padding::ZERO.left(8))
        .clip(true)
    });
    let search = row![field, status].width(Fill).align_y(Center);
    toolbar(palette, title, Some(search.into()), actions)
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

pub(in crate::ui) fn compact_action<'a, M: Clone + 'a>(
    palette: Palette,
    icon: &'static [u8],
    message: Option<M>,
) -> Element<'a, M> {
    button::compact(palette, operation_icon(icon, ICON_SIZE, None), 24.0)
        .on_press_maybe(message)
        .into()
}

pub(in crate::ui) fn save_actions<'a, M: Clone + 'a>(
    palette: Palette,
    undo: Option<M>,
    redo: Option<M>,
    reload: Option<M>,
    save: Option<M>,
) -> Element<'a, M> {
    row![
        compact_action(palette, action::UNDO, undo),
        compact_action(palette, action::REDO, redo),
        action_button(
            palette,
            action::ROTATE_CCW,
            message::ui_reload(),
            button::Tone::Standard,
            Shrink
        )
        .on_press_maybe(reload),
        action_button(
            palette,
            action::CHECK,
            message::ui_save_apply(),
            button::Tone::Success,
            Shrink
        )
        .on_press_maybe(save),
    ]
    .spacing(8)
    .align_y(Center)
    .into()
}

pub(in crate::ui) fn setting_row<'a, M: 'a>(
    palette: Palette,
    title: impl Into<Cow<'a, str>>,
    hint: impl Into<Cow<'a, str>>,
    control: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    property_row(
        control_text::label(palette, title).color(palette.text_bright),
        Some(control_text::caption(palette, hint)),
        control,
    )
}

pub(in crate::ui) fn property_row<'a, M: 'a>(
    title: control_text::Text<'a>,
    hint: Option<control_text::Text<'a>>,
    control: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    row![column![title, hint].spacing(4).width(Fill), control.into()]
        .spacing(SECTION_SPACING)
        .padding(PROPERTY_INDENT)
        .align_y(Center)
        .into()
}

pub(in crate::ui) fn action_button<'a, M: 'a>(
    palette: Palette,
    icon: &'static [u8],
    title: &'a str,
    tone: button::Tone,
    width: Length,
) -> button::Button<'a, M> {
    button::view(
        palette,
        container(
            row![
                operation_icon(icon, ICON_SIZE, None),
                control_text::label(palette, title).color_maybe(None::<Color>),
            ]
            .spacing(8)
            .align_y(Center),
        )
        .center_x(width),
        tone,
    )
    .width(width)
    .padding(8)
}

pub(in crate::ui) fn icon_action<'a, M: 'a>(
    palette: Palette,
    icon: &'static [u8],
) -> button::Button<'a, M> {
    let style = Style {
        radius: 8.into(),
        ..palette.into()
    };
    button::view(
        style,
        operation_icon(icon, ICON_SIZE, None),
        button::Tone::Icon,
    )
}
