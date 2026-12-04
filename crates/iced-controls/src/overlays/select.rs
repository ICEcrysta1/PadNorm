//! 下拉选择的触发器、选项外观、弹层定位与快捷操作。

use std::rc::Rc;

use iced::Border;
use iced::Color;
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
use iced::border::Radius;
use iced::widget::Button;
use iced::widget::Column;
use iced::widget::container;
use iced::widget::row;
use iced::widget::scrollable;
use iced::widget::text;

use super::anchored::Anchor;
use super::anchored::Anchored;
use super::anchored::Content;
use super::scrollbar::Scrollbar;
use crate::button;
use crate::graphics::Graphic;
use crate::graphics::Icon;
use crate::graphics::embedded_svg;
use crate::layout::space;
use crate::style::Style;

/// 文本下拉共用锚定弹层，调用方为当前值与展开选项提供标签。
pub fn view<'a, T, Message>(
    palette: impl Into<Style>,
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
    let palette = palette.into();
    let padding = padding.into();
    let selected_text = selected.as_ref().map(&label).unwrap_or_default();
    if on_select.is_none() {
        let appearance = header_style(palette, button::Status::Disabled);
        return container(
            crate::text::label(palette, selected_text)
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
    let arrow_width = text_size.min(palette.dimensions.select_arrow_max_size);
    // 视口贴合三角形轮廓，避免字体字形留白使箭头偏离右内边距。
    let arrow: Element<'_, ()> = match palette.dropdown_arrow {
        Some(svg) => Graphic::new(embedded_svg(svg), Size::new(arrow_width, arrow_width / 2.0))
            .color(palette.text)
            .into(),
        None => text(<Renderer as iced::advanced::text::Renderer>::ARROW_DOWN_ICON.to_string())
            .font(<Renderer as iced::advanced::text::Renderer>::ICON_FONT)
            .size(arrow_width)
            .color(palette.text)
            .into(),
    };
    let header = button::raw(
        row![
            crate::text::label(palette, selected_text)
                .size(text_size)
                .wrapping(text::Wrapping::None)
                .line_height(text::LineHeight::Absolute(line_height.into()))
                .width(Fill),
            arrow,
        ]
        .spacing(palette.dimensions.select_spacing)
        .align_y(iced::Center),
    )
    .width(Fill)
    .padding(padding)
    .clip(true)
    .style(move |_, status| header_style(palette, status));
    let row = move |option: &T, is_selected| {
        option_row(
            palette,
            crate::text::label(palette, label(option))
                .size(text_size)
                .line_height(text::LineHeight::Absolute(line_height.into()))
                .color_maybe(None::<iced::Color>)
                .width(Fill),
            is_selected,
            padding,
        )
    };
    dropdown(palette, options, selected, on_select, header, row)
}

/// 当前选中项与展开列表共用调用方提供的标签和图标。
pub fn with_icon<'a, T, Message>(
    palette: impl Into<Style>,
    options: &[T],
    selected: Option<T>,
    on_select: Option<impl Fn(T) -> Message + 'a>,
    label: impl Fn(&T) -> String + 'a,
    icon: impl Fn(T) -> Icon + 'a,
) -> Element<'a, Message>
where
    T: Clone + PartialEq + 'a,
    Message: Clone + 'a,
{
    let palette = palette.into();
    let dimensions = palette.dimensions;
    let icon_size = dimensions.select_icon_size;
    let selected_icon: Element<'_, ()> = selected
        .as_ref()
        .map(|value| icon(value.clone()).view(icon_size, 1.0))
        .unwrap_or_else(|| {
            space()
                .width(icon_size as f32)
                .height(icon_size as f32)
                .into()
        });
    let header = button::raw(
        row![
            selected_icon,
            text(selected.as_ref().map(&label).unwrap_or_default())
                .font(palette.font)
                .size(palette.text_size)
                .line_height(text::LineHeight::Absolute(palette.text_line_height.into()))
                .width(Fill),
            text(<Renderer as iced::advanced::text::Renderer>::ARROW_DOWN_ICON.to_string())
                .font(<Renderer as iced::advanced::text::Renderer>::ICON_FONT)
                .size(dimensions.icon_select_arrow_size)
                .color(palette.text),
        ]
        .spacing(dimensions.select_spacing)
        .align_y(iced::Center),
    )
    .width(Fill)
    .height(palette.dimensions.control_height)
    .padding(dimensions.icon_select_padding)
    .style(move |_, status| header_style(palette, status));
    let row = move |option: &T, is_selected| {
        option_row(
            palette,
            row![
                icon(option.clone()).view(icon_size, 1.0),
                text(label(option))
                    .font(palette.font)
                    .size(palette.text_size)
                    .line_height(text::LineHeight::Absolute(palette.text_line_height.into()))
                    .width(Fill),
            ]
            .spacing(dimensions.select_spacing)
            .align_y(iced::Center),
            is_selected,
            dimensions.icon_select_padding,
        )
        .height(palette.dimensions.control_height)
    };
    dropdown(palette, options, selected, on_select, header, row)
}

fn header_style(palette: Style, status: button::Status) -> button::Style {
    button::Style {
        background: Some(palette.background.into()),
        text_color: palette.text_primary,
        border: Border {
            color: if status == button::Status::Hovered {
                palette.outline
            } else {
                palette.control_outline
            },
            width: palette.dimensions.outline_width,
            radius: palette.select_trigger_radius,
        },
        ..Default::default()
    }
}

fn option_row<'a, Message: 'a>(
    palette: Style,
    content: impl Into<Element<'a, Message>>,
    is_selected: bool,
    padding: Padding,
) -> button::Button<'a, Message> {
    button::raw(content)
        .width(Fill)
        .padding(padding)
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
            border: Border {
                radius: palette.select_option_radius,
                ..Border::default()
            },
            ..button::Style::default()
        })
}

fn menu<'a, Message: 'a>(
    palette: Style,
    radius: Radius,
    rows: Column<'a, Message>,
) -> Content<'a, Message> {
    // 选项底色只能矩形裁切，给弧角和描边留出足够的内边距。
    let outline = palette.dimensions.outline_width;
    let corner = <[f32; 4]>::from(radius).into_iter().fold(0.0, f32::max);
    let inset = corner - (corner - outline).max(0.0) * std::f32::consts::FRAC_1_SQRT_2;
    let padding = palette.dimensions.select_panel_padding;
    let right = padding.right.max(inset).max(outline);
    let top = padding.top.max(inset);
    let bottom = padding.bottom.max(inset);
    let edge_inset = (outline + palette.dimensions.select_scrollbar_spacing)
        .max(right)
        .max(top)
        .max(bottom);
    let margin = edge_inset - right;
    let scroll = crate::layout::scroll_column(
        palette,
        rows,
        scrollable::Scrollbar::default()
            .spacing(right - outline)
            .margin(margin),
    )
    .width(Fill)
    .style(move |theme, status| {
        let mut style = crate::layout::scrollable_style(palette, theme, status);
        style.vertical_rail.scroller.background = Color::TRANSPARENT.into();
        style
    });
    let element = container(scroll)
        .width(Fill)
        .padding(Padding {
            top,
            right,
            bottom,
            left: padding.left.max(inset),
        })
        .style(move |_| container::Style {
            background: Some(palette.background.into()),
            border: Border {
                color: palette.control_outline,
                width: outline,
                radius,
            },
            ..container::Style::default()
        })
        .into();
    Content {
        element,
        scrollbar: Some(Scrollbar {
            top: edge_inset - top,
            bottom: edge_inset - bottom,
            margin,
            width: palette.dimensions.scrollbar_width,
            color: palette.drag_handle,
            radius: palette.scrollbar_radius,
        }),
    }
}

/// 按需构建选项及面板，保留菜单状态，用触发器锚定面板。
/// 点击选项时将对应的值交给 `on_select`。
fn dropdown<'a, T, Message>(
    palette: Style,
    options: &[T],
    selected: Option<T>,
    on_select: Option<impl Fn(T) -> Message + 'a>,
    header: Button<'a, ()>,
    row: impl Fn(&T, bool) -> Button<'a, Message> + 'a,
) -> Element<'a, Message>
where
    T: Clone + PartialEq + 'a,
    Message: Clone + 'a,
{
    let enabled = on_select.is_some() && !options.is_empty();
    let options: Rc<[T]> = Rc::from(if enabled { options } else { &[] });
    let menu_options = Rc::clone(&options);
    let menu_selection = selected.clone();
    let on_select = on_select.map(Rc::new);
    let menu_select = on_select.clone();
    let build_menu = move |anchor: Anchor| {
        let Some(menu_select) = menu_select else {
            return Content {
                element: space().into(),
                scrollbar: None,
            };
        };
        let rows = menu_options.iter().enumerate().map(|(index, option)| {
            let options = Rc::clone(&menu_options);
            let select = Rc::clone(&menu_select);
            row(option, menu_selection.as_ref() == Some(option))
                .on_press_with(move || select(options[index].clone()))
                .into()
        });
        menu(
            palette,
            anchor.trigger_radius(palette.select_trigger_radius),
            Column::with_children(rows).width(Fill),
        )
    };
    let header = header.on_press_maybe(enabled.then_some(()));
    Element::new(
        Anchored::new(header, build_menu, position_dropdown)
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

/// 下拉面板与触发器等宽，优先向空间较充足的一侧展开。
fn position_dropdown<Message>(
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
#[path = "../../tests/src/overlays/select_test.rs"]
mod tests;
