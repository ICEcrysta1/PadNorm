//! 锚定弹层的公共状态、事件委托与鼠标隔离；调用方提供内容、定位和自身快捷操作。

use iced::Element;
use iced::Event;
use iced::Length;
use iced::Rectangle;
use iced::Renderer;
use iced::Size;
use iced::Theme;
use iced::Vector;
use iced::advanced::Clipboard;
use iced::advanced::Layout;
use iced::advanced::Shell;
use iced::advanced::Widget;
use iced::advanced::layout;
use iced::advanced::mouse;
use iced::advanced::overlay;
use iced::advanced::renderer;
use iced::advanced::widget;
use iced::border::Radius;
use iced::keyboard;
use iced::touch;
use iced::widget::Button;

use crate::interaction::forward_requests;

#[derive(Clone, Copy)]
pub(super) struct Anchor {
    pub(super) bounds: Rectangle,
    pub(super) content: Rectangle,
}

impl Anchor {
    /// 与 Iced 绘制触发器时的半径上限一致。
    pub(super) fn trigger_radius(self, radius: Radius) -> Radius {
        let limit = self.bounds.width.min(self.bounds.height) / 2.0;
        Radius {
            top_left: radius.top_left.min(limit),
            top_right: radius.top_right.min(limit),
            bottom_right: radius.bottom_right.min(limit),
            bottom_left: radius.bottom_left.min(limit),
        }
    }
}

type ContentLayout<'a, Message> = dyn Fn(
        &mut dyn Widget<Message, Theme, Renderer>,
        &mut widget::Tree,
        &Renderer,
        Anchor,
        Size,
    ) -> layout::Node
    + 'a;
type Shortcut<'a, Message> = dyn Fn(&Event, keyboard::Modifiers, Rectangle, mouse::Cursor, &mut Shell<'_, Message>) -> bool
    + 'a;
type ContentBuilder<'a, Message> = dyn FnOnce(Anchor) -> Element<'a, Message> + 'a;

#[derive(Default)]
struct State {
    open: bool,
    modifiers: keyboard::Modifiers,
}

pub(super) struct Anchored<'a, Message> {
    trigger: Element<'a, ()>,
    content: Option<Element<'a, Message>>,
    build_content: Option<Box<ContentBuilder<'a, Message>>>,
    position: Box<ContentLayout<'a, Message>>,
    on_shortcut: Option<Box<Shortcut<'a, Message>>>,
    enabled: bool,
}
impl<'a, Message> Anchored<'a, Message> {
    pub(super) fn new(
        trigger: Button<'a, ()>,
        content: impl FnOnce(Anchor) -> Element<'a, Message> + 'a,
        position: impl Fn(
            &mut dyn Widget<Message, Theme, Renderer>,
            &mut widget::Tree,
            &Renderer,
            Anchor,
            Size,
        ) -> layout::Node
        + 'a,
    ) -> Self {
        Self {
            trigger: trigger.into(),
            content: None,
            build_content: Some(Box::new(content)),
            position: Box::new(position),
            on_shortcut: None,
            enabled: true,
        }
    }

    pub(super) fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub(super) fn on_shortcut(
        mut self,
        shortcut: impl Fn(
            &Event,
            keyboard::Modifiers,
            Rectangle,
            mouse::Cursor,
            &mut Shell<'_, Message>,
        ) -> bool
        + 'a,
    ) -> Self {
        self.on_shortcut = Some(Box::new(shortcut));
        self
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Anchored<'_, Message> {
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<State>()
    }

    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(State::default())
    }

    fn children(&self) -> Vec<widget::Tree> {
        vec![
            widget::Tree::new(&self.trigger),
            self.content
                .as_ref()
                .map_or_else(widget::Tree::empty, widget::Tree::new),
        ]
    }

    fn diff(&self, tree: &mut widget::Tree) {
        if !self.enabled {
            tree.state.downcast_mut::<State>().open = false;
        }
        tree.children[0].diff(&self.trigger);
        if let Some(content) = &self.content {
            tree.children[1].diff(content);
        }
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
        let state = tree.state.downcast_mut::<State>();
        if let Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) = event {
            state.modifiers = *modifiers;
        }
        if !self.enabled {
            return;
        }
        if !state.open
            && self.on_shortcut.as_ref().is_some_and(|shortcut| {
                shortcut(event, state.modifiers, layout.bounds(), cursor, shell)
            })
        {
            return;
        }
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
        let open = &mut tree.state.downcast_mut::<State>().open;
        if !*open {
            return None;
        }
        #[expect(clippy::expect_used, reason = "触发器的 layout 固定创建一个内容节点")]
        let trigger = layout
            .children()
            .next()
            .expect("弹层触发器布局必须包含内容节点");
        let anchor = Anchor {
            bounds: Rectangle::new(layout.position() + translation, layout.bounds().size()),
            content: trigger.bounds() + translation,
        };
        let tree = &mut tree.children[1];
        if let Some(build_content) = self.build_content.take() {
            let content = build_content(anchor);
            tree.diff(&content);
            self.content = Some(content);
        }
        Some(overlay::Element::new(Box::new(Panel {
            content: self.content.as_mut()?,
            tree,
            open,
            anchor,
            position: self.position.as_ref(),
            parent_viewport: *viewport,
        })))
    }
}

struct Panel<'a, 'b, Message> {
    content: &'a mut Element<'b, Message>,
    tree: &'a mut widget::Tree,
    open: &'a mut bool,
    anchor: Anchor,
    position: &'a ContentLayout<'b, Message>,
    parent_viewport: Rectangle,
}

impl<Message> overlay::Overlay<Message, Theme, Renderer> for Panel<'_, '_, Message> {
    fn layout(&mut self, renderer: &Renderer, bounds: Size) -> layout::Node {
        (self.position)(
            self.content.as_widget_mut(),
            self.tree,
            renderer,
            self.anchor,
            bounds,
        )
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
        forward_requests(&local, shell);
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
        if !cursor.is_over(layout.bounds()) {
            return mouse::Interaction::None;
        }
        // None 会让 Iced 继续查询底层分栏；弹层留白也必须明确占用普通箭头。
        self.content
            .as_widget()
            .mouse_interaction(self.tree, layout, cursor, &layout.bounds(), renderer)
            .max(mouse::Interaction::Idle)
    }
}
