//! 文本下拉选择，选中值和选项由调用方持有。

use std::{rc::Rc, sync::OnceLock};

use iced::advanced::{Widget, layout, mouse, widget};
use iced::widget::{
    Column, Space, button, container, overlay::menu, pick_list, row, scrollable, svg, text,
};
use iced::{Border, Element, Event, Fill, Padding, Point, Renderer, Shadow, Size, Theme};

use crate::assets::navigation;

use super::super::theme;
use super::anchored::{Anchor, Anchored};

pub(in crate::ui) fn select<'a, T, Message>(
    options: &[T],
    selected: Option<T>,
    on_select: Option<impl Fn(T) -> Message + 'a>,
    padding: impl Into<Padding>,
    (text_size, line_height): (f32, f32),
) -> Element<'a, Message>
where
    T: Clone + PartialEq + ToString + 'a,
    Message: Clone + 'a,
{
    let padding = padding.into();
    let Some(on_select) = on_select else {
        let appearance = style(pick_list::Status::Active);
        return container(
            super::label(
                selected
                    .as_ref()
                    .map(ToString::to_string)
                    .unwrap_or_default(),
            )
            .size(text_size)
            .line_height(text::LineHeight::Absolute(line_height.into()))
            .color(theme::text_primary().scale_alpha(0.5)),
        )
        .width(Fill)
        .padding(padding)
        .style(move |_| container::Style {
            background: Some(appearance.background),
            border: appearance.border,
            ..container::Style::default()
        })
        .into();
    };
    pick_list(options.to_vec(), selected, on_select)
        .width(Fill)
        .padding(padding)
        .font(theme::FONT)
        .text_size(text_size)
        .text_line_height(text::LineHeight::Absolute(line_height.into()))
        .handle(pick_list::Handle::Arrow {
            size: Some(text_size.min(13.0).into()),
        })
        .style(|_, status| style(status))
        .menu_style(|_| menu::Style {
            background: theme::background().into(),
            border: Border {
                color: theme::control_outline(),
                width: 1.0,
                radius: 6.0.into(),
            },
            text_color: theme::text_primary(),
            selected_text_color: theme::blue_text(),
            selected_background: theme::accent_background().into(),
            shadow: Shadow::default(),
        })
        .into()
}

/// 设置页的文本选择器；文字左对齐，箭头贴合右内边距。
pub(in crate::ui) fn settings_select<'a, T, Message>(
    options: &[T],
    selected: Option<T>,
    on_select: Option<impl Fn(T) -> Message + 'a>,
    padding: impl Into<Padding>,
    (text_size, line_height): (f32, f32),
) -> Element<'a, Message>
where
    T: Clone + PartialEq + ToString + 'a,
    Message: Clone + 'a,
{
    let padding = padding.into();
    let selected_text = selected
        .as_ref()
        .map(ToString::to_string)
        .unwrap_or_default();
    let Some(on_select) = on_select else {
        let appearance = style(pick_list::Status::Active);
        return container(
            super::label(selected_text)
                .size(text_size)
                .wrapping(text::Wrapping::None)
                .line_height(text::LineHeight::Absolute(line_height.into()))
                .color(theme::text_primary().scale_alpha(0.5))
                .width(Fill),
        )
        .width(Fill)
        .clip(true)
        .padding(padding)
        .style(move |_| container::Style {
            background: Some(appearance.background),
            border: appearance.border,
            ..Default::default()
        })
        .into();
    };
    let arrow_width = text_size.min(8.0);
    // 视口贴合三角形轮廓，避免字体字形留白使箭头偏离右内边距。
    static ARROW: OnceLock<svg::Handle> = OnceLock::new();
    let header = button(
        row![
            super::label(selected_text)
                .size(text_size)
                .wrapping(text::Wrapping::None)
                .line_height(text::LineHeight::Absolute(line_height.into()))
                .width(Fill),
            super::Graphic::new(
                ARROW
                    .get_or_init(|| svg::Handle::from_memory(navigation::TRIANGLE_DOWN))
                    .clone(),
                iced::Size::new(arrow_width, arrow_width / 2.0),
            )
            .color(theme::text()),
        ]
        .spacing(8)
        .align_y(iced::Center),
    )
    .width(Fill)
    .padding(padding)
    .on_press_maybe((!options.is_empty()).then_some(()))
    .clip(true)
    .style(|_, status| {
        let appearance = style(if status == button::Status::Hovered {
            pick_list::Status::Hovered
        } else {
            pick_list::Status::Active
        });
        button::Style {
            background: Some(appearance.background),
            text_color: appearance.text_color,
            border: appearance.border,
            ..Default::default()
        }
    });
    let row = move |index, option: &T, is_selected| {
        button(
            super::label(option.to_string())
                .size(text_size)
                .line_height(text::LineHeight::Absolute(line_height.into()))
                .color(if is_selected {
                    theme::blue_text()
                } else {
                    theme::text_primary()
                })
                .width(Fill),
        )
        .width(Fill)
        .padding(padding)
        .on_press(index)
        .style(move |_, status| button::Style {
            background: Some(
                if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                    theme::control_hover()
                } else if is_selected {
                    theme::accent_background()
                } else {
                    theme::background()
                }
                .into(),
            ),
            ..Default::default()
        })
        .into()
    };
    dropdown(options, selected, on_select, header, row)
}

/// 当前选中项与展开列表共用调用方提供的标签和图标。
pub(in crate::ui) fn with_icon<'a, T, Message>(
    options: &[T],
    selected: Option<T>,
    on_select: impl Fn(T) -> Message + 'a,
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
                .color(theme::text()),
        ]
        .spacing(8)
        .align_y(iced::Center),
    )
    .width(Fill)
    .height(40)
    .padding([4, 12])
    .on_press_maybe((!options.is_empty()).then_some(()))
    .style(|_, status| {
        let style = style(if matches!(status, button::Status::Hovered) {
            pick_list::Status::Hovered
        } else {
            pick_list::Status::Active
        });
        button::Style {
            background: Some(style.background),
            text_color: style.text_color,
            border: style.border,
            ..button::Style::default()
        }
    });
    let row = move |index, option: &T, is_selected| {
        button(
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
        )
        .width(Fill)
        .height(40)
        .padding([4, 12])
        .on_press(index)
        .style(move |_, status| button::Style {
            background: Some(
                if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                    theme::control_hover()
                } else if is_selected {
                    theme::accent_background()
                } else {
                    theme::background()
                }
                .into(),
            ),
            text_color: if is_selected {
                theme::blue_text()
            } else {
                theme::text_primary()
            },
            ..button::Style::default()
        })
        .into()
    };
    dropdown(options, selected, on_select, header, row)
}

fn dropdown<'a, T, Message>(
    options: &[T],
    selected: Option<T>,
    on_select: impl Fn(T) -> Message + 'a,
    header: iced::widget::Button<'a, ()>,
    row: impl Fn(usize, &T, bool) -> Element<'a, usize> + 'a,
) -> Element<'a, Message>
where
    T: Clone + PartialEq + 'a,
    Message: 'a,
{
    let options: Rc<[T]> = Rc::from(options);
    let menu_options = Rc::clone(&options);
    let menu_selection = selected.clone();
    let on_select = Rc::new(on_select);
    let menu_select = Rc::clone(&on_select);
    let menu = move || {
        let rows = menu_options
            .iter()
            .enumerate()
            .map(|(index, option)| row(index, option, menu_selection.as_ref() == Some(option)));
        let content: Element<'a, usize> = container(
            scrollable(Column::with_children(rows).width(Fill))
                .width(Fill)
                .style(super::scrollable_style)
                .direction(scrollable::Direction::Vertical(
                    scrollable::Scrollbar::default()
                        .width(4)
                        .scroller_width(4)
                        .spacing(4),
                )),
        )
        .width(Fill)
        .padding(1)
        .style(|_| container::Style {
            background: Some(theme::background().into()),
            border: Border {
                color: theme::control_outline(),
                width: 1.0,
                radius: 6.0.into(),
            },
            ..container::Style::default()
        })
        .into();
        content.map(move |index| (menu_select)(menu_options[index].clone()))
    };
    Element::new(Anchored::new(header, menu, position).on_shortcut(
        move |event, modifiers, bounds, cursor, shell| {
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
                if let Some(option) = next.and_then(|index| options.get(index)) {
                    shell.publish((on_select)(option.clone()));
                }
                shell.capture_event();
                return true;
            }

            false
        },
    ))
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

fn style(status: pick_list::Status) -> pick_list::Style {
    pick_list::Style {
        text_color: theme::text_primary(),
        placeholder_color: theme::text(),
        handle_color: theme::text(),
        background: theme::background().into(),
        border: Border {
            color: match status {
                pick_list::Status::Opened { .. } => theme::blue(),
                pick_list::Status::Hovered => theme::outline(),
                pick_list::Status::Active => theme::control_outline(),
            },
            width: 1.0,
            radius: 6.0.into(),
        },
    }
}

#[cfg(test)]
#[path = "../../../tests/src/ui/controls/select_test.rs"]
mod tests;
