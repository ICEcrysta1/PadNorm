//! 共用的页头、设置分组、搜索框与保存操作。

use std::borrow::Cow;

use iced_controls::Element;
use iced_controls::button;
use iced_controls::input;
use iced_controls::interaction::lock_input;
use iced_controls::layout::Center;
use iced_controls::layout::Expansion;
use iced_controls::layout::Fill;
use iced_controls::layout::Padding;
use iced_controls::layout::Shrink;
use iced_controls::layout::collapsible;
use iced_controls::layout::column;
use iced_controls::layout::container;
use iced_controls::layout::divider;
use iced_controls::layout::list_panel;
use iced_controls::layout::row;
use iced_controls::style::Style;
use iced_controls::text as control_text;
use padnorm_i18n::message;

use crate::assets::action;
use crate::ui::app::theme::ITEM_SPACING;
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

/// 设置与文档在各自的可用区域内居中，窄窗口占满内宽。
pub(in crate::ui) fn centered_content<'a, M: 'a>(
    content: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    container(container(content).width(Fill).max_width(768))
        .center_x(Fill)
        .into()
}

pub(in crate::ui) fn settings_panel<'a, M: 'a>(
    palette: Palette,
    locked: bool,
    sections: Vec<Element<'a, M>>,
) -> Element<'a, M> {
    let content = centered_content(column(sections).spacing(SECTION_SPACING).width(Fill));
    list_panel(palette, None, lock_input(locked, content))
}

pub(in crate::ui) fn settings_section<'a, M: Clone + 'a>(
    palette: Palette,
    title: &'a str,
    expansion: Option<&'a Expansion>,
    on_toggle: M,
    content: impl FnOnce() -> Element<'a, M>,
) -> Element<'a, M> {
    let mut style = section_style(palette);
    style.dimensions.section_spacing = SECTION_SPACING;
    collapsible(style, title, expansion, on_toggle, None, || {
        container(content())
            .padding(PROPERTY_INDENT)
            .width(Fill)
            .into()
    })
    .into()
}

pub(in crate::ui) fn header<'a, M: 'a>(
    palette: Palette,
    title: impl Into<Cow<'a, str>>,
    actions: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    toolbar(palette, title, None, actions.into())
}

pub(in crate::ui) fn search_field<'a, M: Clone + 'a>(
    palette: Palette,
    placeholder: &str,
    value: &str,
    on_input: impl Fn(String) -> M + 'a,
    action: Option<Element<'a, M>>,
) -> Element<'a, M> {
    input::search(
        palette,
        placeholder,
        value,
        action::SEARCH,
        on_input,
        action,
    )
}

pub(in crate::ui) fn search_header<'a, M: Clone + 'a>(
    palette: Palette,
    title: &'a str,
    placeholder: &'a str,
    value: &'a str,
    on_input: impl Fn(String) -> M + 'a,
    detail: Option<&'a str>,
    actions: Element<'a, M>,
) -> Element<'a, M> {
    let dimensions = Style::from(palette).dimensions;
    let field = container(search_field(palette, placeholder, value, on_input, None)).width(384);
    let status = detail.map(|text| {
        control_text::clip_horizontal(
            container(
                control_text::label(palette, text)
                    .color(palette.foreground_secondary)
                    .wrapping(control_text::text::Wrapping::None),
            )
            .width(Fill)
            .center_y(dimensions.control_height)
            .padding(Padding::ZERO.left(8)),
        )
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
    let title = control_text::clip_horizontal(
        container(control_text::label(palette, title).wrapping(control_text::text::Wrapping::None))
            .width(if search.is_some() { Shrink } else { Fill })
            .padding(Padding::new(ITEM_SPACING).left(8)),
    );
    let line = Style::from(palette).dimensions.divider_thickness;
    let content = if let Some(search) = search {
        row![title, search, actions].spacing(8)
    } else {
        row![title, actions].spacing(12)
    };
    column![
        content
            .align_y(Center)
            .padding(Padding::new(8.0).bottom(8.0 - line)),
        divider(palette, palette.outline),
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
    row![
        button::icon(palette, action::UNDO).on_press_maybe(undo),
        button::icon(palette, action::REDO).on_press_maybe(redo),
        button::action(
            palette,
            action::ROTATE_CCW,
            message::ui_reload(),
            button::Tone::Outline,
            Shrink
        )
        .on_press_maybe(reload),
        button::action(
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
