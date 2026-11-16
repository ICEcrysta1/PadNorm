//! 文本下拉选择，选中值和选项由调用方持有。

use std::sync::OnceLock;

use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer, widget};
use iced::widget::{
    Column, Space, button, container, overlay::menu, pick_list, row, scrollable, svg, text,
};
use iced::{
    Border, Element, Event, Fill, Length, Padding, Point, Rectangle, Renderer, Shadow, Size, Theme,
    Vector, keyboard, touch,
};

use super::super::theme;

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

/// 设置页的文本选择器；左右等宽留白让文字相对整个选择框居中。
pub(in crate::ui) fn centered_select<'a, T, Message>(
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
                .width(Fill)
                .align_x(iced::Center),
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
            Space::new().width(arrow_width),
            super::label(selected_text)
                .size(text_size)
                .wrapping(text::Wrapping::None)
                .line_height(text::LineHeight::Absolute(line_height.into()))
                .width(Fill)
                .align_x(iced::Center),
            svg(ARROW.get_or_init(|| svg::Handle::from_memory(
                br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 4"><path d="M0 0H8L4 4Z"/></svg>"#
            )).clone())
                .width(arrow_width)
                .height(arrow_width / 2.0)
                .style(|_, _| svg::Style { color: Some(theme::text()) }),
        ]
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
    let rows = options.iter().enumerate().map(|(index, option)| {
        let is_selected = selected.as_ref() == Some(option);
        button(
            super::label(option.to_string())
                .size(text_size)
                .line_height(text::LineHeight::Absolute(line_height.into()))
                .color(if is_selected {
                    theme::blue_text()
                } else {
                    theme::text_primary()
                })
                .width(Fill)
                .align_x(iced::Center),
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
    });
    let rows = rows.collect();
    dropdown(options, selected, on_select, header.into(), rows)
}

/// 映射目标与展开列表共用同一 SVG 或 PNG 图标来源；业务只持有选中值。
pub(in crate::ui) fn with_icon<'a, T, Message>(
    options: &[T],
    selected: Option<T>,
    on_select: impl Fn(T) -> Message + 'a,
    icon: impl Fn(T) -> super::Icon + 'a,
) -> Element<'a, Message>
where
    T: Clone + PartialEq + ToString + 'a,
    Message: Clone + 'a,
{
    let selected_icon: Element<'_, ()> = selected
        .as_ref()
        .map(|value| icon(value.clone()).view(32, 1.0))
        .unwrap_or_else(|| Space::new().width(32).height(32).into());
    let header = button(
        row![
            selected_icon,
            text(
                selected
                    .as_ref()
                    .map(ToString::to_string)
                    .unwrap_or_default()
            )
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
    let rows = options.iter().enumerate().map(|(index, option)| {
        let is_selected = selected.as_ref() == Some(option);
        button(
            row![
                icon(option.clone()).view(32, 1.0),
                text(option.to_string())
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
    });
    let rows = rows.collect();
    dropdown(options, selected, on_select, header.into(), rows)
}

fn dropdown<'a, T, Message>(
    options: &[T],
    selected: Option<T>,
    on_select: impl Fn(T) -> Message + 'a,
    header: Element<'a, ()>,
    rows: Vec<Element<'a, usize>>,
) -> Element<'a, Message>
where
    T: Clone + PartialEq + 'a,
    Message: 'a,
{
    let menu = container(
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
    });

    Element::new(IconSelect {
        header,
        menu: menu.into(),
        options: options.to_vec(),
        selected,
        on_select: Box::new(on_select),
    })
}

#[derive(Default)]
struct IconState {
    open: bool,
    modifiers: keyboard::Modifiers,
}

/// Iced 的原生菜单只渲染文本；这里仅负责弹层状态，内容与滚动仍复用原生控件。
struct IconSelect<'a, T, Message> {
    header: Element<'a, ()>,
    menu: Element<'a, usize>,
    options: Vec<T>,
    selected: Option<T>,
    on_select: Box<dyn Fn(T) -> Message + 'a>,
}

impl<T: Clone + PartialEq, Message> Widget<Message, Theme, Renderer>
    for IconSelect<'_, T, Message>
{
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<IconState>()
    }

    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(IconState::default())
    }

    fn children(&self) -> Vec<widget::Tree> {
        vec![
            widget::Tree::new(&self.header),
            widget::Tree::new(&self.menu),
        ]
    }

    fn diff(&self, tree: &mut widget::Tree) {
        tree.children[0].diff(&self.header);
        tree.children[1].diff(&self.menu);
    }

    fn size(&self) -> Size<Length> {
        self.header.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut widget::Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.header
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
        self.header.as_widget().draw(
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
        self.header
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
        let state = tree.state.downcast_mut::<IconState>();
        if let Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) = event {
            state.modifiers = *modifiers;
        }
        if let Event::Mouse(mouse::Event::WheelScrolled {
            delta: mouse::ScrollDelta::Lines { y, .. },
        }) = event
            && state.modifiers.command()
            && !state.open
            && cursor.is_over(layout.bounds())
        {
            let selected = self
                .options
                .iter()
                .position(|option| Some(option) == self.selected.as_ref());
            let next = if *y < 0.0 {
                selected.map_or(Some(0), |index| index.checked_add(1))
            } else if *y > 0.0 {
                selected.map_or(self.options.len().checked_sub(1), |index| {
                    index.checked_sub(1)
                })
            } else {
                None
            };
            if let Some(option) = next.and_then(|index| self.options.get(index)) {
                shell.publish((self.on_select)(option.clone()));
            }
            shell.capture_event();
            return;
        }

        let mut messages = Vec::new();
        let mut local = Shell::new(&mut messages);
        self.header.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            &mut local,
            viewport,
        );
        forward_requests(&local, shell);
        if !local.is_empty() {
            state.open = true;
            shell.request_redraw();
            shell.invalidate_layout();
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
        self.header.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn overlay<'a>(
        &'a mut self,
        tree: &'a mut widget::Tree,
        layout: Layout<'a>,
        _renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'a, Message, Theme, Renderer>> {
        let state = tree.state.downcast_mut::<IconState>();
        state.open.then(|| {
            overlay::Element::new(Box::new(IconMenu {
                content: &mut self.menu,
                tree: &mut tree.children[1],
                open: &mut state.open,
                options: &self.options,
                on_select: &self.on_select,
                anchor: Rectangle::new(layout.position() + translation, layout.bounds().size()),
                parent_viewport: *viewport,
            }))
        })
    }
}

struct IconMenu<'a, 'b, T, Message> {
    content: &'a mut Element<'b, usize>,
    tree: &'a mut widget::Tree,
    open: &'a mut bool,
    options: &'a [T],
    on_select: &'a dyn Fn(T) -> Message,
    anchor: Rectangle,
    parent_viewport: Rectangle,
}

impl<T: Clone, Message> overlay::Overlay<Message, Theme, Renderer>
    for IconMenu<'_, '_, T, Message>
{
    fn layout(&mut self, renderer: &Renderer, bounds: Size) -> layout::Node {
        let above = self.anchor.y.max(0.0);
        let below = (bounds.height - self.anchor.y - self.anchor.height).max(0.0);
        let down = below >= above;
        let width = self.anchor.width.min(bounds.width);
        let limits = layout::Limits::new(
            Size::new(width, 0.0),
            Size::new(width, if down { below } else { above }),
        );
        let node = self
            .content
            .as_widget_mut()
            .layout(self.tree, renderer, &limits);
        let position = Point::new(
            self.anchor.x.clamp(0.0, (bounds.width - width).max(0.0)),
            if down {
                self.anchor.y + self.anchor.height
            } else {
                self.anchor.y - node.size().height
            },
        );
        node.move_to(position)
    }

    fn draw(
        &self,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        self.content.as_widget().draw(
            self.tree,
            renderer,
            theme,
            style,
            layout,
            cursor,
            &layout.bounds(),
        );
    }

    fn operate(
        &mut self,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(self.tree, layout, renderer, operation);
    }

    fn update(
        &mut self,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
    ) {
        let outside_press = match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                !cursor.is_over(layout.bounds())
            }
            Event::Touch(touch::Event::FingerPressed { position, .. }) => {
                !layout.bounds().contains(*position)
            }
            _ => false,
        };
        if outside_press
            || matches!(
                event,
                Event::Keyboard(keyboard::Event::KeyPressed {
                    key: keyboard::Key::Named(keyboard::key::Named::Escape),
                    ..
                })
            )
        {
            *self.open = false;
            shell.capture_event();
            shell.request_redraw();
            shell.invalidate_layout();
            return;
        }

        let mut messages = Vec::new();
        {
            let mut local = Shell::new(&mut messages);
            self.content.as_widget_mut().update(
                self.tree,
                event,
                layout,
                cursor,
                renderer,
                clipboard,
                &mut local,
                &layout.bounds(),
            );
            forward_requests(&local, shell);
        }
        if let Some(index) = messages.first() {
            *self.open = false;
            shell.publish((self.on_select)(self.options[*index].clone()));
            shell.request_redraw();
            shell.invalidate_layout();
        }
        if (cursor.is_over(layout.bounds()) && matches!(event, Event::Mouse(_) | Event::Touch(_)))
            || (cursor.is_over(self.parent_viewport)
                && matches!(
                    event,
                    Event::Mouse(
                        mouse::Event::WheelScrolled { .. }
                            | mouse::Event::ButtonPressed(mouse::Button::Middle)
                    )
                ))
        {
            shell.capture_event();
        }
    }

    fn mouse_interaction(
        &self,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            self.tree,
            layout,
            cursor,
            &layout.bounds(),
            renderer,
        )
    }
}

/// 内部按钮的消息只改变展开状态，保留其重绘、布局和事件处理结果。
fn forward_requests<A, B>(source: &Shell<'_, A>, target: &mut Shell<'_, B>) {
    if source.is_event_captured() {
        target.capture_event();
    }
    target.request_redraw_at(source.redraw_request());
    if source.is_layout_invalid() {
        target.invalidate_layout();
    }
    if source.are_widgets_invalid() {
        target.invalidate_widgets();
    }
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
mod tests {
    use super::*;
    use iced::advanced::{clipboard, overlay::Overlay as _};

    #[test]
    #[ignore = "需要GPU的无窗口事件回归"]
    fn open_icon_menu_keeps_native_scroll_and_blocks_parent_scroll() {
        #[derive(Default)]
        struct Offset(f32, Rectangle);

        impl widget::Operation for Offset {
            fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn widget::Operation)) {
                operate(self);
            }

            fn scrollable(
                &mut self,
                _id: Option<&widget::Id>,
                bounds: Rectangle,
                _content_bounds: Rectangle,
                translation: Vector,
                _state: &mut dyn widget::operation::Scrollable,
            ) {
                self.0 = translation.y;
                self.1 = bounds;
            }
        }

        let runtime = <iced::executor::Default as iced::executor::Executor>::new().unwrap();
        let renderer = runtime
            .block_on(<Renderer as renderer::Headless>::new(
                theme::FONT,
                theme::TEXT_SIZE.into(),
                Some("wgpu"),
            ))
            .expect("无窗口事件回归需要可用的GPU");
        // 保存期间的下拉框与数值轨道不接受输入，也不能打开菜单。
        let mut readonly: Element<'_, usize> = iced::widget::column![
            super::select(
                &[0, 1],
                Some(0),
                None::<fn(i32) -> usize>,
                [10, 12],
                (theme::TEXT_SIZE, theme::TEXT_LINE_HEIGHT),
            ),
            super::centered_select(
                &[0, 1],
                Some(0),
                None::<fn(i32) -> usize>,
                [7, 10],
                (theme::CAPTION_SIZE, 16.0),
            ),
            crate::ui::controls::slider(0.0..=100.0, 50.0, 1.0, None::<fn(f32) -> usize>),
        ]
        .spacing(8)
        .into();
        let mut readonly_tree = widget::Tree::new(&readonly);
        let readonly_bounds = Rectangle::with_size(Size::new(280.0, 120.0));
        let readonly_node = readonly.as_widget_mut().layout(
            &mut readonly_tree,
            &renderer,
            &layout::Limits::new(readonly_bounds.size(), readonly_bounds.size()),
        );
        for cursor in [
            Point::new(30.0, 20.0),
            Point::new(140.0, 67.0),
            Point::new(140.0, 97.0),
        ] {
            for event in [
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
                Event::Mouse(mouse::Event::WheelScrolled {
                    delta: mouse::ScrollDelta::Lines { x: 0.0, y: 1.0 },
                }),
            ] {
                let mut messages = Vec::new();
                readonly.as_widget_mut().update(
                    &mut readonly_tree,
                    &event,
                    Layout::new(&readonly_node),
                    mouse::Cursor::Available(cursor),
                    &renderer,
                    &mut clipboard::Null,
                    &mut Shell::new(&mut messages),
                    &readonly_bounds,
                );
                assert!(messages.is_empty());
                assert!(
                    readonly
                        .as_widget_mut()
                        .overlay(
                            &mut readonly_tree,
                            Layout::new(&readonly_node),
                            &renderer,
                            &readonly_bounds,
                            Vector::ZERO,
                        )
                        .is_none()
                );
            }
        }
        let mut centered = super::centered_select(
            &[0, 1],
            Some(0),
            Some(|value| value),
            7,
            (theme::CAPTION_SIZE, 16.0),
        );
        let mut centered_tree = widget::Tree::new(&centered);
        let centered_viewport = Rectangle::with_size(Size::new(100.0, 400.0));
        let centered_node = centered.as_widget_mut().layout(
            &mut centered_tree,
            &renderer,
            &layout::Limits::new(Size::new(100.0, 0.0), centered_viewport.size()),
        );
        assert_eq!(centered_node.size().height, 30.0);
        let content = Layout::new(&centered_node).children().next().unwrap();
        let arrow = content.children().nth(2).unwrap().bounds();
        assert_eq!(content.bounds().x, 7.0);
        assert_eq!(content.bounds().y, 7.0);
        assert_eq!(centered_node.size().width - arrow.x - arrow.width, 7.0);
        assert_eq!(arrow.center_y(), centered_node.size().height / 2.0);
        assert_eq!(
            content.children().nth(1).unwrap().bounds().center_x(),
            centered_node.size().width / 2.0
        );
        let mut selected = Vec::new();
        for event in [
            mouse::Event::ButtonPressed(mouse::Button::Left),
            mouse::Event::ButtonReleased(mouse::Button::Left),
        ] {
            centered.as_widget_mut().update(
                &mut centered_tree,
                &Event::Mouse(event),
                Layout::new(&centered_node),
                mouse::Cursor::Available(Point::new(50.0, 15.0)),
                &renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut selected),
                &centered_viewport,
            );
        }
        {
            let mut overlay = centered
                .as_widget_mut()
                .overlay(
                    &mut centered_tree,
                    Layout::new(&centered_node),
                    &renderer,
                    &centered_viewport,
                    Vector::ZERO,
                )
                .unwrap();
            let menu = overlay.as_overlay_mut();
            let node = menu.layout(&renderer, centered_viewport.size());
            for event in [
                mouse::Event::ButtonPressed(mouse::Button::Left),
                mouse::Event::ButtonReleased(mouse::Button::Left),
            ] {
                menu.update(
                    &Event::Mouse(event),
                    Layout::new(&node),
                    mouse::Cursor::Available(Point::new(50.0, 76.0)),
                    &renderer,
                    &mut clipboard::Null,
                    &mut Shell::new(&mut selected),
                );
            }
        }
        assert_eq!(selected, vec![1]);
        assert!(!centered_tree.state.downcast_ref::<IconState>().open);
        let temporary_root = std::env::temp_dir().canonicalize().unwrap();
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = temporary_root.join(format!(
            "padnorm-properties-{}-{unique}",
            std::process::id()
        ));
        let settings =
            crate::settings::Settings::load_at(&directory.join("settings.yaml")).unwrap();
        let device = crate::devices::gamepad::find("dualsense_5").unwrap();
        crate::mapping::Profile::load_active(&directory, &settings, device).unwrap();
        let saved = crate::mapping::Snapshot::read(&directory, device).unwrap();
        let page = crate::ui::pages::button_mapping::Page::new(directory.clone(), saved);
        let mut properties = page.properties();
        let mut properties_tree = widget::Tree::new(&properties);
        let viewport = Rectangle::with_size(Size::new(280.0, 480.0));
        let properties_node = properties.as_widget_mut().layout(
            &mut properties_tree,
            &renderer,
            &layout::Limits::new(viewport.size(), viewport.size()),
        );
        let mut probe = Offset::default();
        properties.as_widget_mut().operate(
            &mut properties_tree,
            Layout::new(&properties_node),
            &renderer,
            &mut probe,
        );
        let editor_bounds = probe.1;
        assert_eq!(editor_bounds.x, 0.0);
        assert_eq!(editor_bounds.width, viewport.width);
        let gutters = [
            Point::new(1.0, editor_bounds.center_y()),
            Point::new(279.0, editor_bounds.center_y()),
        ];
        for cursor in gutters
            .into_iter()
            .chain([Point::new(1.0, viewport.height - 30.0)])
        {
            let before = probe.0;
            properties.as_widget_mut().update(
                &mut properties_tree,
                &Event::Mouse(mouse::Event::WheelScrolled {
                    delta: mouse::ScrollDelta::Pixels { x: 0.0, y: -8.0 },
                }),
                Layout::new(&properties_node),
                mouse::Cursor::Available(cursor),
                &renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut Vec::new()),
                &viewport,
            );
            properties.as_widget_mut().operate(
                &mut properties_tree,
                Layout::new(&properties_node),
                &renderer,
                &mut probe,
            );
            if editor_bounds.contains(cursor) {
                assert!(probe.0 > before);
            } else {
                assert_eq!(probe.0, before);
            }
        }
        let mut content: Element<'_, usize> = scrollable(Space::new().width(Fill).height(1000))
            .width(Fill)
            .height(120)
            .into();
        let mut tree = widget::Tree::new(&content);
        let mut open = true;
        let mut menu = IconMenu {
            content: &mut content,
            tree: &mut tree,
            open: &mut open,
            options: &[0],
            on_select: &|value| value,
            anchor: Rectangle::new(Point::new(20.0, 20.0), Size::new(200.0, 40.0)),
            parent_viewport: editor_bounds,
        };
        let node = menu.layout(&renderer, Size::new(640.0, 480.0));
        let inside = Point::new(100.0, 100.0);
        let parent = Point::new(250.0, editor_bounds.center_y());
        let outside = Point::new(500.0, 300.0);
        let dispatch = |menu: &mut IconMenu<'_, '_, usize, usize>, event: &Event, cursor| {
            let mut messages = Vec::new();
            let mut shell = Shell::new(&mut messages);
            menu.update(
                event,
                Layout::new(&node),
                mouse::Cursor::Available(cursor),
                &renderer,
                &mut clipboard::Null,
                &mut shell,
            );
            assert!(shell.is_empty());
            (shell.is_event_captured(), shell.is_layout_invalid())
        };
        let offset = |menu: &mut IconMenu<'_, '_, usize, usize>| {
            let mut offset = Offset::default();
            menu.operate(Layout::new(&node), &renderer, &mut offset);
            offset.0
        };
        let wheel = |delta| Event::Mouse(mouse::Event::WheelScrolled { delta });

        assert!(
            dispatch(
                &mut menu,
                &wheel(mouse::ScrollDelta::Lines { x: 0.0, y: -1.0 }),
                inside,
            )
            .0
        );
        let scrolled = offset(&mut menu);
        assert!(scrolled > 0.0);
        assert!(*menu.open);

        for delta in [
            mouse::ScrollDelta::Lines { x: 0.0, y: -1.0 },
            mouse::ScrollDelta::Pixels { x: 0.0, y: -40.0 },
        ] {
            for cursor in [parent, gutters[0], gutters[1]] {
                assert!(dispatch(&mut menu, &wheel(delta), cursor).0);
            }
            assert!(!dispatch(&mut menu, &wheel(delta), outside).0);
            assert_eq!(offset(&mut menu), scrolled);
            assert!(*menu.open);
        }
        let middle = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Middle));
        assert!(dispatch(&mut menu, &middle, parent).0);
        assert!(!dispatch(&mut menu, &middle, outside).0);
        assert_eq!(offset(&mut menu), scrolled);

        for y in [-10000.0, 10000.0] {
            let event = wheel(mouse::ScrollDelta::Pixels { x: 0.0, y });
            assert!(dispatch(&mut menu, &event, inside).0);
            let edge = offset(&mut menu);
            assert!(dispatch(&mut menu, &event, inside).0);
            assert_eq!(offset(&mut menu), edge);
            assert!(*menu.open);
        }
        for event in [
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Escape),
                modified_key: keyboard::Key::Named(keyboard::key::Named::Escape),
                physical_key: keyboard::key::Physical::Code(keyboard::key::Code::Escape),
                location: keyboard::Location::Standard,
                modifiers: keyboard::Modifiers::default(),
                text: None,
                repeat: false,
            }),
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        ] {
            *menu.open = true;
            assert_eq!(dispatch(&mut menu, &event, parent), (true, true));
            assert!(!*menu.open);
        }
        let cleanup = directory.canonicalize().unwrap();
        assert!(cleanup.starts_with(&temporary_root) && cleanup != temporary_root);
        std::fs::remove_dir_all(cleanup).unwrap();
    }
}
