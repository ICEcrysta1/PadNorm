//! 文本下拉选择，选中值和选项由调用方持有。

use std::rc::Rc;

use iced::Border;
use iced::Element;
use iced::Event;
use iced::Fill;
use iced::Padding;
use iced::Point;
use iced::Renderer;
use iced::Size;
use iced::Theme;
use iced::advanced::Widget;
use iced::advanced::layout;
use iced::advanced::mouse;
use iced::advanced::widget;
use iced::widget::Column;
use iced::widget::Space;
use iced::widget::button;
use iced::widget::container;
use iced::widget::row;
use iced::widget::scrollable;
use iced::widget::text;

use crate::assets::navigation;

use super::super::theme::Palette;
use super::super::theme::{self};
use super::anchored::Anchor;
use super::anchored::Anchored;

/// 文本下拉共用锚定弹层，调用方为当前值与展开选项提供标签。
#[expect(
    clippy::disallowed_methods,
    reason = "公共下拉框自绘触发器并复用锚定弹层"
)]
pub(in crate::ui) fn select<'a, T, Message>(
    palette: Palette,
    options: &[T],
    selected: Option<T>,
    on_select: Option<impl Fn(T) -> Message + 'a>,
    label: impl Fn(&T) -> String + 'a,
    padding: impl Into<Padding>,
    (text_size, line_height): (f32, f32),
) -> Element<'a, Message>
where
    T: Clone + PartialEq + 'a,
    Message: Clone + 'a,
{
    let padding = padding.into();
    let selected_text = selected.as_ref().map(&label).unwrap_or_default();
    if on_select.is_none() {
        let appearance = header_style(palette, button::Status::Disabled);
        return container(
            super::label(palette, selected_text)
                .size(text_size)
                .wrapping(text::Wrapping::None)
                .line_height(text::LineHeight::Absolute(line_height.into()))
                .color(palette.text_primary.scale_alpha(0.5))
                .width(Fill),
        )
        .width(Fill)
        .clip(true)
        .padding(padding)
        .style(move |_| container::Style {
            background: appearance.background,
            border: appearance.border,
            ..Default::default()
        })
        .into();
    }
    let arrow_width = text_size.min(8.0);
    // 视口贴合三角形轮廓，避免字体字形留白使箭头偏离右内边距。
    let header = button(
        row![
            super::label(palette, selected_text)
                .size(text_size)
                .wrapping(text::Wrapping::None)
                .line_height(text::LineHeight::Absolute(line_height.into()))
                .width(Fill),
            super::Graphic::new(
                super::embedded_svg(navigation::TRIANGLE_DOWN),
                iced::Size::new(arrow_width, arrow_width / 2.0),
            )
            .color(palette.text),
        ]
        .spacing(8)
        .align_y(iced::Center),
    )
    .width(Fill)
    .padding(padding)
    .clip(true)
    .style(move |_, status| header_style(palette, status));
    let row = move |index, option: &T, is_selected| {
        option_row(
            palette,
            super::label(palette, label(option))
                .size(text_size)
                .line_height(text::LineHeight::Absolute(line_height.into()))
                .color_maybe(None::<iced::Color>)
                .width(Fill),
            index,
            is_selected,
            padding,
        )
        .into()
    };
    dropdown(palette, options, selected, on_select, header, row)
}

/// 当前选中项与展开列表共用调用方提供的标签和图标。
#[expect(
    clippy::disallowed_methods,
    reason = "公共图标下拉框自绘触发器并复用锚定弹层"
)]
pub(in crate::ui) fn with_icon<'a, T, Message>(
    palette: Palette,
    options: &[T],
    selected: Option<T>,
    on_select: Option<impl Fn(T) -> Message + 'a>,
    label: impl Fn(&T) -> String + 'a,
    icon: impl Fn(T) -> super::Icon + 'a,
) -> Element<'a, Message>
where
    T: Clone + PartialEq + 'a,
    Message: Clone + 'a,
{
    let selected_icon: Element<'_, ()> = selected
        .as_ref()
        .map(|value| icon(value.clone()).view(32, 1.0))
        .unwrap_or_else(|| Space::new().width(32).height(32).into());
    let header = button(
        row![
            selected_icon,
            text(selected.as_ref().map(&label).unwrap_or_default())
                .font(theme::FONT)
                .size(theme::TEXT_SIZE)
                .line_height(text::LineHeight::Absolute(theme::TEXT_LINE_HEIGHT.into()))
                .width(Fill),
            text(<Renderer as iced::advanced::text::Renderer>::ARROW_DOWN_ICON.to_string())
                .font(<Renderer as iced::advanced::text::Renderer>::ICON_FONT)
                .size(12)
                .color(palette.text),
        ]
        .spacing(8)
        .align_y(iced::Center),
    )
    .width(Fill)
    .height(40)
    .padding([4, 12])
    .style(move |_, status| header_style(palette, status));
    let row = move |index, option: &T, is_selected| {
        option_row(
            palette,
            row![
                icon(option.clone()).view(32, 1.0),
                text(label(option))
                    .font(theme::FONT)
                    .size(theme::TEXT_SIZE)
                    .line_height(text::LineHeight::Absolute(theme::TEXT_LINE_HEIGHT.into()))
                    .width(Fill),
            ]
            .spacing(8)
            .align_y(iced::Center),
            index,
            is_selected,
            Padding::from([4, 12]),
        )
        .height(40)
        .into()
    };
    dropdown(palette, options, selected, on_select, header, row)
}

fn header_style(palette: Palette, status: button::Status) -> button::Style {
    button::Style {
        background: Some(palette.background.into()),
        text_color: palette.text_primary,
        border: Border {
            color: if status == button::Status::Hovered {
                palette.outline
            } else {
                palette.control_outline
            },
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "公共下拉框负责选项原生按钮的交互与样式"
)]
fn option_row<'a>(
    palette: Palette,
    content: impl Into<Element<'a, usize>>,
    index: usize,
    is_selected: bool,
    padding: Padding,
) -> button::Button<'a, usize> {
    button(content)
        .width(Fill)
        .padding(padding)
        .on_press(index)
        .style(move |_, status| button::Style {
            background: Some(
                if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                    palette.control_hover
                } else if is_selected {
                    palette.accent_background
                } else {
                    palette.background
                }
                .into(),
            ),
            text_color: if is_selected {
                palette.blue_text
            } else {
                palette.text_primary
            },
            ..button::Style::default()
        })
}

fn dropdown<'a, T, Message>(
    palette: Palette,
    options: &[T],
    selected: Option<T>,
    on_select: Option<impl Fn(T) -> Message + 'a>,
    header: iced::widget::Button<'a, ()>,
    row: impl Fn(usize, &T, bool) -> Element<'a, usize> + 'a,
) -> Element<'a, Message>
where
    T: Clone + PartialEq + 'a,
    Message: 'a,
{
    let enabled = on_select.is_some() && !options.is_empty();
    let options: Rc<[T]> = Rc::from(if enabled { options } else { &[] });
    let menu_options = Rc::clone(&options);
    let menu_selection = selected.clone();
    let on_select = on_select.map(Rc::new);
    let menu_select = on_select.clone();
    let menu = move || {
        let Some(menu_select) = menu_select else {
            return Space::new().into();
        };
        let rows = menu_options
            .iter()
            .enumerate()
            .map(|(index, option)| row(index, option, menu_selection.as_ref() == Some(option)));
        let content: Element<'a, usize> = container(
            super::layout::scroll_column(
                palette,
                Column::with_children(rows).width(Fill),
                scrollable::Scrollbar::default().spacing(4),
            )
            .width(Fill),
        )
        .width(Fill)
        .padding(1)
        .style(move |_| container::Style {
            background: Some(palette.background.into()),
            border: Border {
                color: palette.control_outline,
                width: 1.0,
                radius: 6.0.into(),
            },
            ..container::Style::default()
        })
        .into();
        content.map(move |index| (menu_select)(menu_options[index].clone()))
    };
    let header = header.on_press_maybe(enabled.then_some(()));
    Element::new(
        Anchored::new(header, menu, position)
            .enabled(enabled)
            .on_shortcut(move |event, modifiers, bounds, cursor, shell| {
                if let Event::Mouse(mouse::Event::WheelScrolled {
                    delta: mouse::ScrollDelta::Lines { y, .. },
                }) = event
                    && modifiers.command()
                    && cursor.is_over(bounds)
                {
                    let selected = options
                        .iter()
                        .position(|option| Some(option) == selected.as_ref());
                    let next = if *y < 0.0 {
                        selected.map_or(Some(0), |index| index.checked_add(1))
                    } else if *y > 0.0 {
                        selected.map_or(options.len().checked_sub(1), |index| index.checked_sub(1))
                    } else {
                        None
                    };
                    if let Some(option) = next.and_then(|index| options.get(index))
                        && let Some(on_select) = &on_select
                    {
                        shell.publish(on_select(option.clone()));
                    }
                    shell.capture_event();
                    return true;
                }

                false
            }),
    )
}

fn position<Message>(
    content: &mut dyn Widget<Message, Theme, Renderer>,
    tree: &mut widget::Tree,
    renderer: &Renderer,
    anchor: Anchor,
    bounds: Size,
) -> layout::Node {
    let above = anchor.bounds.y.max(0.0);
    let below = (bounds.height - anchor.bounds.y - anchor.bounds.height).max(0.0);
    let down = below >= above;
    let width = anchor.bounds.width.min(bounds.width);
    let limits = layout::Limits::new(
        Size::new(width, 0.0),
        Size::new(width, if down { below } else { above }),
    );
    let node = content.layout(tree, renderer, &limits);
    let position = Point::new(
        anchor.bounds.x.clamp(0.0, (bounds.width - width).max(0.0)),
        if down {
            anchor.bounds.y + anchor.bounds.height
        } else {
            anchor.bounds.y - node.size().height
        },
    );
    node.move_to(position)
}

#[cfg(test)]
#[path = "../../../tests/src/ui/controls/select_test.rs"]
mod tests;
