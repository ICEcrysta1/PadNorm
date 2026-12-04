//! 下拉选择的触发器、选项外观、弹层定位与快捷操作。

use std::rc::Rc;

use iced::Border;
use iced::Color;
use iced::Element;
use iced::Event;
use iced::Fill;
use iced::Length;
use iced::Padding;
use iced::Point;
use iced::Rectangle;
use iced::Renderer;
use iced::Size;
use iced::Theme;
use iced::Vector;
use iced::advanced::Clipboard;
use iced::advanced::Layout;
use iced::advanced::Renderer as _;
use iced::advanced::Shell;
use iced::advanced::Widget;
use iced::advanced::layout;
use iced::advanced::mouse;
use iced::advanced::overlay;
use iced::advanced::renderer;
use iced::advanced::widget;
use iced::border::Radius;
use iced::touch;
use iced::widget::Button;
use iced::widget::Column;
use iced::widget::container;
use iced::widget::row;
use iced::widget::scrollable;
use iced::widget::text;

use super::anchored::Anchor;
use super::anchored::Anchored;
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
) -> Element<'a, Message> {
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
    container(Element::new(MenuScroll {
        scroll,
        top: edge_inset - top,
        bottom: edge_inset - bottom,
        margin,
        width: palette.dimensions.scrollbar_width,
        color: palette.drag_handle,
        radius: palette.scrollbar_radius,
    }))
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
    .into()
}

/// 滑块使用单独的轨道边界，列表布局和滚动状态仍由 Iced 管理。
struct MenuScroll<'a, Message> {
    scroll: scrollable::Scrollable<'a, Message>,
    top: f32,
    bottom: f32,
    margin: f32,
    width: f32,
    color: Color,
    radius: Radius,
}

#[derive(Default)]
struct MenuScrollState {
    offset: f32,
    dragging: bool,
}

impl widget::Operation for MenuScrollState {
    fn traverse(&mut self, _: &mut dyn FnMut(&mut dyn widget::Operation)) {}

    fn scrollable(
        &mut self,
        _: Option<&widget::Id>,
        _: Rectangle,
        _: Rectangle,
        translation: Vector,
        _: &mut dyn widget::operation::Scrollable,
    ) {
        self.offset = translation.y;
    }
}

impl<Message> MenuScroll<'_, Message> {
    fn track(&self, layout: Layout<'_>) -> Option<(Rectangle, f32)> {
        let bounds = layout.bounds();
        let content_height = layout.children().next()?.bounds().height;
        let height = bounds.height - self.top - self.bottom;
        (content_height > bounds.height && height > 0.0).then_some((
            Rectangle {
                x: bounds.x + bounds.width - self.margin - self.width,
                y: bounds.y + self.top,
                width: self.width,
                height,
            },
            content_height,
        ))
    }
}

impl<Message> Widget<Message, Theme, Renderer> for MenuScroll<'_, Message> {
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<MenuScrollState>()
    }

    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(MenuScrollState::default())
    }

    fn children(&self) -> Vec<widget::Tree> {
        vec![widget::Tree::new(
            &self.scroll as &dyn Widget<Message, Theme, Renderer>,
        )]
    }

    fn diff(&self, tree: &mut widget::Tree) {
        tree.children[0].diff(&self.scroll as &dyn Widget<Message, Theme, Renderer>);
    }

    fn size(&self) -> Size<Length> {
        self.scroll.size()
    }

    fn layout(
        &mut self,
        tree: &mut widget::Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let scroll = &mut tree.children[0];
        let node = self.scroll.layout(scroll, renderer, limits);
        let state = tree.state.downcast_mut::<MenuScrollState>();
        self.scroll
            .operate(scroll, Layout::new(&node), renderer, state);
        node
    }

    fn operate(
        &mut self,
        tree: &mut widget::Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        let scroll = &mut tree.children[0];
        self.scroll.operate(scroll, layout, renderer, operation);
        let state = tree.state.downcast_mut::<MenuScrollState>();
        self.scroll.operate(scroll, layout, renderer, state);
    }

    fn update(
        &mut self,
        tree: &mut widget::Tree,
        event: &Event,
        layout: Layout<'_>,
        mut cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<MenuScrollState>();
        if matches!(
            event,
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                | Event::Touch(touch::Event::FingerLifted { .. } | touch::Event::FingerLost { .. })
        ) {
            state.dragging = false;
        }
        if let Some((track, _)) = self.track(layout) {
            let bounds = layout.bounds();
            let pressed = matches!(
                event,
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                    | Event::Touch(touch::Event::FingerPressed { .. })
            );
            if pressed {
                state.dragging = cursor.position().is_some_and(|position| {
                    bounds.contains(position) && position.x >= track.x - self.margin
                });
            }
            if state.dragging
                && (pressed
                    || matches!(
                        event,
                        Event::Mouse(mouse::Event::CursorMoved { .. })
                            | Event::Touch(touch::Event::FingerMoved { .. })
                    ))
                && let Some(position) = cursor.land().position()
            {
                // Iced 仍以完整视口为拖动范围，将指针位置映射到它的轨道。
                let relative_y = ((position.y - track.y) / track.height).clamp(0.0, 1.0);
                let y = bounds.y + relative_y * bounds.height;
                // 落在底部留白的按下仍须命中 Iced 的滚动条，下边界本身不计入命中区。
                let y = if pressed {
                    y.min((bounds.y + bounds.height).next_down())
                } else {
                    y
                };
                cursor = cursor + Vector::new(0.0, y - position.y);
            }
        }
        let scroll = &mut tree.children[0];
        self.scroll.update(
            scroll, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
        self.scroll.operate(scroll, layout, renderer, state);
    }

    fn draw(
        &self,
        tree: &widget::Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.scroll.draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
        if let Some((track, content_height)) = self.track(layout)
            && let Some(clip) = track.intersection(viewport)
        {
            let state = tree.state.downcast_ref::<MenuScrollState>();
            let height = layout.bounds().height;
            let relative = (state.offset / (content_height - height)).clamp(0.0, 1.0);
            let thumb_height =
                (height * height / content_height).max(2.0).min(height) * track.height / height;
            renderer.with_layer(clip, |renderer| {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: Rectangle {
                            y: track.y + relative * (track.height - thumb_height),
                            height: thumb_height,
                            ..track
                        },
                        border: Border {
                            radius: self.radius,
                            ..Border::default()
                        },
                        ..renderer::Quad::default()
                    },
                    self.color,
                );
            });
        }
    }

    fn mouse_interaction(
        &self,
        tree: &widget::Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.scroll
            .mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut widget::Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.scroll.overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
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
            return space().into();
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
