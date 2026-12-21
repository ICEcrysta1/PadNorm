//! 共用的页头、设置列、搜索框与保存操作。

use std::borrow::Cow;

use iced_controls::Element;
use iced_controls::button;
use iced_controls::input;
use iced_controls::layout::Center;
use iced_controls::layout::Column;
use iced_controls::layout::Fill;
use iced_controls::layout::Padding;
use iced_controls::layout::Shrink;
use iced_controls::layout::column;
use iced_controls::layout::container;
use iced_controls::layout::divider;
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

/// 工作区宽 1016 时左右各留 196，缩窄时优先收起留白。
pub(in crate::ui) fn settings_column<'a, M: 'a>(sections: Column<'a, M>) -> Element<'a, M> {
    container(sections.spacing(SECTION_SPACING).width(Fill).max_width(624))
        .center_x(Fill)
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
