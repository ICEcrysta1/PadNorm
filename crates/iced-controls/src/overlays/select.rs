//! 下拉选择的触发器、选项外观、弹层定位与快捷操作。

use std::cell::Cell;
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
use iced::advanced::renderer;
use iced::advanced::widget;
use iced::border::Radius;
use iced::keyboard;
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
    T: Clone + PartialEq + 'static,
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
    let row = move |option: &T| {
        let label = label(option);
        let row = option_row(
            crate::text::label(palette, label.clone())
                .size(text_size)
                .line_height(text::LineHeight::Absolute(line_height.into()))
                .color_maybe(None::<iced::Color>)
                .width(Fill),
            padding,
        );
        (label, row)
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
    T: Clone + PartialEq + 'static,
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
    let row = move |option: &T| {
        let label = label(option);
        let row = option_row(
            row![
                Graphic::square(icon(option.clone()), icon_size).inherit_opacity(),
                text(label.clone())
                    .font(palette.font)
                    .size(palette.text_size)
                    .line_height(text::LineHeight::Absolute(palette.text_line_height.into()))
                    .width(Fill),
            ]
            .spacing(dimensions.select_spacing)
            .align_y(iced::Center),
            dimensions.icon_select_padding,
        )
        .height(palette.dimensions.control_height);
        (label, row)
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
    content: impl Into<Element<'a, Message>>,
    padding: Padding,
) -> button::Button<'a, Message> {
    button::raw(content).width(Fill).padding(padding)
}

fn option_style(
    palette: Style,
    status: button::Status,
    is_selected: bool,
    opacity: f32,
) -> button::Style {
    button::Style {
        background: Some(
            if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                palette.control_hover
            } else if is_selected {
                palette.accent_background
            } else {
                Color::TRANSPARENT
            }
            .scale_alpha(opacity)
            .into(),
        ),
        text_color: if is_selected {
            palette.blue_text
        } else {
            palette.text_primary
        }
        .scale_alpha(opacity),
        border: Border {
            radius: palette.select_option_radius,
            ..Border::default()
        },
        ..button::Style::default()
    }
}

pub(super) struct Dropdown {
    pub(super) scrollbar: Scrollbar,
    pub(super) insets: Padding,
    pub(super) opacity: Rc<Cell<f32>>,
    pub(super) down: bool,
    background: Color,
    border: Border,
}

impl Dropdown {
    pub(super) fn draw_join(&self, renderer: &mut Renderer, bounds: Rectangle, clip: Rectangle) {
        let half = bounds.height / 2.0;
        let (extend, trim) = if self.down {
            (Padding::ZERO.bottom(half), Padding::ZERO.top(half))
        } else {
            (Padding::ZERO.top(half), Padding::ZERO.bottom(half))
        };
        if let Some(join) = bounds.shrink(trim).intersection(&clip) {
            self.frame(renderer, bounds.expand(extend), join);
        }
    }

    /// 只改变显示范围，保持长列表的排版、滚动位置和键盘焦点。
    pub(super) fn visible(&self, bounds: Rectangle) -> Rectangle {
        let height = bounds.height * self.opacity.get();
        Rectangle {
            y: if self.down {
                bounds.y
            } else {
                bounds.y + bounds.height - height
            },
            height,
            ..bounds
        }
    }

    /// 触发器和列表分层绘制同一外框，连接处只保留触发器自己的圆角描边。
    pub(super) fn frame(&self, renderer: &mut Renderer, bounds: Rectangle, clip: Rectangle) {
        let opacity = self.opacity.get();
        renderer.with_layer(clip, |renderer| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds,
                    border: Border {
                        color: self.border.color.scale_alpha(opacity),
                        ..self.border
                    },
                    ..renderer::Quad::default()
                },
                self.background.scale_alpha(opacity),
            );
        });
    }
}

fn menu<'a, Message: 'a>(
    palette: Style,
    radius: Radius,
    rows: Column<'a, Message>,
    opacity: Rc<Cell<f32>>,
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
        .into();
    Content {
        element,
        dropdown: Some(Dropdown {
            opacity,
            insets: Padding::ZERO.top(top).bottom(bottom),
            down: true,
            background: palette.background,
            border: Border {
                color: palette.control_outline,
                width: outline,
                radius,
            },
            scrollbar: Scrollbar {
                top: edge_inset - top,
                bottom: edge_inset - bottom,
                margin,
                width: palette.dimensions.scrollbar_width,
                color: palette.drag_handle,
                radius: palette.scrollbar_radius,
            },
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
    row: impl Fn(&T) -> (String, Button<'a, Message>) + 'a,
) -> Element<'a, Message>
where
    T: Clone + PartialEq + 'static,
    Message: Clone + 'a,
{
    let enabled = on_select.is_some() && !options.is_empty();
    let options: Rc<[T]> = Rc::from(if enabled { options } else { &[] });
    let menu_options = Rc::clone(&options);
    let menu_selection = selected.clone();
    let on_select = on_select.map(Rc::new);
    let menu_select = on_select.clone();
    let build_menu = move |anchor: Anchor| {
        let Some(menu_select) = &menu_select else {
            return Content {
                element: space().into(),
                dropdown: None,
            };
        };
        let focus = Rc::new(Cell::new(None));
        let opacity = Rc::new(Cell::new(anchor.opacity));
        let mut labels = Vec::with_capacity(menu_options.len());
        let rows = menu_options.iter().enumerate().map(|(index, option)| {
            let options = Rc::clone(&menu_options);
            let select = Rc::clone(menu_select);
            let (label, row) = row(option);
            labels.push(label);
            let focused = Rc::clone(&focus);
            let opacity = Rc::clone(&opacity);
            let selected = menu_selection.as_ref() == Some(option);
            row.on_press_with(move || select(options[index].clone()))
                .style(move |_, status| {
                    option_style(
                        palette,
                        status,
                        focused.get().map_or(selected, |item| item == index),
                        opacity.get(),
                    )
                })
                .into()
        });
        let mut content = menu(
            palette,
            anchor.trigger_radius(palette.select_trigger_radius),
            Column::with_children(rows).width(Fill),
            opacity,
        );
        content.element = Element::new(Menu {
            content: content.element,
            labels,
            selected: menu_options
                .iter()
                .position(|option| Some(option) == menu_selection.as_ref()),
            options: Rc::clone(&menu_options),
            focus,
            on_select: menu_select.clone(),
        });
        content
    };
    let menu_bounds = palette.dimensions.select_menu_bounds;
    let dropdown = Anchored::new(
        header,
        enabled,
        palette.popup_transition,
        build_menu,
        move |content, tree, renderer, anchor, bounds| {
            let window = Rectangle::with_size(bounds);
            let area = menu_bounds.map_or(window, |mut area| {
                // 横向滚动移动整个面板，纵向滚动只移动面板内的控件。
                area.x += anchor.translation.x;
                window.intersection(&area).unwrap_or_default()
            });
            position_dropdown(content, tree, renderer, anchor.bounds, area)
        },
    );
    Element::new(
        dropdown
            // 只有组合键滚轮切换选项，普通滚轮仍交给外层列表。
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

/// 原文和统一转写共用匹配规则，单字符键名优先于同首字母的长名称。
fn next_match(labels: &[String], current: Option<usize>, input: &str) -> Option<usize> {
    if input.is_empty() {
        return None;
    }
    let input = input.to_lowercase();
    let start = current.map_or(0, |index| index + 1);
    let candidates = (0..labels.len()).map(|offset| (start + offset) % labels.len());
    let mut first = None;
    for index in candidates {
        let label = labels[index].trim().to_lowercase();
        let folded = deunicode::deunicode_with_tofu(&label, "").to_lowercase();
        if label == input || folded == input {
            return Some(index);
        }
        if first.is_none() && (label.starts_with(&input) || folded.starts_with(&input)) {
            first = Some(index);
        }
    }
    first
}

struct Menu<'a, T, Message> {
    content: Element<'a, Message>,
    labels: Vec<String>,
    selected: Option<usize>,
    options: Rc<[T]>,
    // 控件树保存选项值，行样式只读取当前列表中的位置。
    focus: Rc<Cell<Option<usize>>>,
    on_select: Rc<dyn Fn(T) -> Message + 'a>,
}

impl<T: Clone + PartialEq + 'static, Message> Widget<Message, Theme, Renderer>
    for Menu<'_, T, Message>
{
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<Option<T>>()
    }

    fn state(&self) -> widget::tree::State {
        self.focus.set(None);
        widget::tree::State::new(None::<T>)
    }

    fn children(&self) -> Vec<widget::Tree> {
        vec![widget::Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut widget::Tree) {
        let focused = tree.state.downcast_mut::<Option<T>>();
        let index = focused
            .as_ref()
            .and_then(|value| self.options.iter().position(|item| item == value));
        if index.is_none() {
            *focused = None;
        }
        self.focus.set(index);
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut widget::Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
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
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn operate(
        &mut self,
        tree: &mut widget::Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut widget::Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if let Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event
            && !modifiers.logo()
            && !modifiers.control()
            && !modifiers.alt()
        {
            let current = self.focus.get().or(self.selected);
            match key.as_ref() {
                keyboard::Key::Character(input) => {
                    if let Some(index) = next_match(&self.labels, current, input) {
                        *tree.state.downcast_mut::<Option<T>>() = Some(self.options[index].clone());
                        self.focus.set(Some(index));
                        // 面板布局由本模块创建：外框 -> 滚动区 -> 选项列。
                        if let Some(bounds) = layout
                            .children()
                            .next()
                            .and_then(|scroll| scroll.children().next())
                            .and_then(|rows| rows.children().nth(index))
                            .map(|row| row.bounds())
                        {
                            self.content.as_widget_mut().operate(
                                &mut tree.children[0],
                                layout,
                                renderer,
                                &mut Reveal(bounds),
                            );
                        }
                        shell.request_redraw();
                    }
                    shell.capture_event();
                    return;
                }
                keyboard::Key::Named(keyboard::key::Named::Enter) => {
                    if let Some(index) = current {
                        shell.publish((self.on_select)(self.options[index].clone()));
                    }
                    shell.capture_event();
                    return;
                }
                _ => {}
            }
        }
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &widget::Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }
}

struct Reveal(Rectangle);

impl widget::Operation for Reveal {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn widget::Operation)) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        _: Option<&widget::Id>,
        bounds: Rectangle,
        _: Rectangle,
        translation: Vector,
        state: &mut dyn widget::operation::Scrollable,
    ) {
        let top = self.0.y - bounds.y;
        let bottom = top + self.0.height - bounds.height;
        state.scroll_to(scrollable::AbsoluteOffset {
            x: None,
            y: Some(translation.y.max(bottom).min(top).max(0.0)),
        });
    }
}

/// 在指定区域内选择空间较充足的一侧，长列表在剩余高度内滚动。
fn position_dropdown<Message>(
    content: &mut dyn Widget<Message, Theme, Renderer>,
    tree: &mut widget::Tree,
    renderer: &Renderer,
    anchor: Rectangle,
    area: Rectangle,
) -> layout::Node {
    let bottom = area.y + area.height;
    let top_edge = anchor.y.clamp(area.y, bottom);
    let bottom_edge = (anchor.y + anchor.height).clamp(area.y, bottom);
    let above = top_edge - area.y;
    let below = bottom - bottom_edge;
    let down = below >= above;
    let width = anchor.width.min(area.width);
    let limits = layout::Limits::new(
        Size::new(width, 0.0),
        Size::new(width, if down { below } else { above }),
    );
    let node = content.layout(tree, renderer, &limits);
    let position = Point::new(
        anchor.x.clamp(area.x, area.x + (area.width - width)),
        if down {
            bottom_edge
        } else {
            top_edge - node.size().height
        },
    );
    node.move_to(position)
}

#[cfg(test)]
#[path = "../../tests/src/overlays/select_test.rs"]
mod tests;
