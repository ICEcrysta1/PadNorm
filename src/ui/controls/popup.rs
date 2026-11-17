//! 按钮锚定的小面板；展开状态由控件维护，内容与业务消息由页面提供。

use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer, widget};
use iced::widget::Button;
use iced::{
    Element, Event, Length, Point, Rectangle, Renderer, Size, Theme, Vector, keyboard, touch,
};

use super::super::theme;

pub(in crate::ui) const CONTENT_PADDING: f32 = 10.0;

pub(in crate::ui) fn popup_panel<'a, Message: 'a>(
    trigger: Button<'a, ()>,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    Element::new(Popup {
        trigger: trigger.into(),
        content: super::panel(content, theme::panel())
            .width(Length::Shrink)
            .height(Length::Shrink)
            .padding(CONTENT_PADDING)
            .into(),
    })
}

struct Popup<'a, Message> {
    trigger: Element<'a, ()>,
    content: Element<'a, Message>,
}

impl<Message> Widget<Message, Theme, Renderer> for Popup<'_, Message> {
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<bool>()
    }

    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(false)
    }

    fn children(&self) -> Vec<widget::Tree> {
        vec![
            widget::Tree::new(&self.trigger),
            widget::Tree::new(&self.content),
        ]
    }

    fn diff(&self, tree: &mut widget::Tree) {
        tree.children[0].diff(&self.trigger);
        tree.children[1].diff(&self.content);
    }

    fn size(&self) -> Size<Length> {
        self.trigger.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut widget::Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.trigger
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
        self.trigger.as_widget().draw(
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
        self.trigger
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
        let mut messages = Vec::new();
        let mut local = Shell::new(&mut messages);
        self.trigger.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            &mut local,
            viewport,
        );
        super::forward_requests(&local, shell);
        if !local.is_empty() {
            *tree.state.downcast_mut::<bool>() = true;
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
        self.trigger.as_widget().mouse_interaction(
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
        let open = tree.state.downcast_mut::<bool>();
        (*open).then(|| {
            overlay::Element::new(Box::new(Panel {
                content: &mut self.content,
                tree: &mut tree.children[1],
                open,
                anchor: Rectangle {
                    x: layout.children().next().unwrap().bounds().x + translation.x,
                    ..Rectangle::new(layout.position() + translation, layout.bounds().size())
                },
                parent_viewport: *viewport,
            }))
        })
    }
}

struct Panel<'a, 'b, Message> {
    content: &'a mut Element<'b, Message>,
    tree: &'a mut widget::Tree,
    open: &'a mut bool,
    anchor: Rectangle,
    parent_viewport: Rectangle,
}

impl<Message> overlay::Overlay<Message, Theme, Renderer> for Panel<'_, '_, Message> {
    fn layout(&mut self, renderer: &Renderer, bounds: Size) -> layout::Node {
        let gap = 6.0;
        let above = (self.anchor.y - gap).max(0.0);
        let below = (bounds.height - self.anchor.y - self.anchor.height - gap).max(0.0);
        let node = self.content.as_widget_mut().layout(
            self.tree,
            renderer,
            &layout::Limits::new(Size::ZERO, Size::new(bounds.width, above.max(below))),
        );
        let position = Point::new(
            // 面板和菜单按钮各有一层留白，图标内容仍与触发图标对齐。
            (self.anchor.x - CONTENT_PADDING * 2.0)
                .clamp(0.0, (bounds.width - node.size().width).max(0.0)),
            if node.size().height <= below {
                self.anchor.y + self.anchor.height + gap
            } else {
                self.anchor.y - gap - node.size().height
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
        super::forward_requests(&local, shell);
        if !local.is_empty() {
            *self.open = false;
            shell.request_redraw();
            shell.invalidate_layout();
        }
        for message in messages {
            shell.publish(message);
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
