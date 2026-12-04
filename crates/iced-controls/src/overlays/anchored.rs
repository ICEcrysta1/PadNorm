//! 锚定弹层的公共状态、事件委托与鼠标隔离；调用方提供内容、定位和自身快捷操作。

use iced::Border;
use iced::Color;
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
use iced::advanced::Renderer as _;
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
type ContentBuilder<'a, Message> = dyn FnOnce(Anchor) -> Content<'a, Message> + 'a;

pub(super) struct Content<'a, Message> {
    pub(super) element: Element<'a, Message>,
    pub(super) scrollbar: Option<Scrollbar>,
}

/// 滑块在独立轨道内绘制，实际列表布局和滚动交互交给 Iced。
#[derive(Clone, Copy)]
pub(super) struct Scrollbar {
    pub(super) top: f32,
    pub(super) bottom: f32,
    pub(super) margin: f32,
    pub(super) width: f32,
    pub(super) color: Color,
    pub(super) radius: Radius,
}

#[derive(Clone, Copy)]
struct ScrollViewport {
    bounds: Rectangle,
    content_height: f32,
    offset: f32,
}

#[derive(Default)]
struct ScrollState {
    viewport: Option<ScrollViewport>,
    dragging: bool,
}

impl widget::Operation for ScrollState {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn widget::Operation)) {
        if self.viewport.is_none() {
            operate(self);
        }
    }

    fn scrollable(
        &mut self,
        _: Option<&widget::Id>,
        bounds: Rectangle,
        content: Rectangle,
        translation: Vector,
        _: &mut dyn widget::operation::Scrollable,
    ) {
        self.viewport = Some(ScrollViewport {
            bounds,
            content_height: content.height,
            offset: translation.y,
        });
    }
}

impl Scrollbar {
    fn track(self, viewport: ScrollViewport) -> Option<Rectangle> {
        let bounds = viewport.bounds;
        let height = bounds.height - self.top - self.bottom;
        (viewport.content_height > bounds.height && height > 0.0).then_some(Rectangle {
            x: bounds.x + bounds.width - self.margin - self.width,
            y: bounds.y + self.top,
            width: self.width,
            height,
        })
    }

    fn cursor(
        self,
        state: &mut ScrollState,
        event: &Event,
        cursor: mouse::Cursor,
    ) -> mouse::Cursor {
        if matches!(
            event,
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                | Event::Touch(touch::Event::FingerLifted { .. } | touch::Event::FingerLost { .. })
        ) {
            state.dragging = false;
            return cursor;
        }
        let Some(viewport) = state.viewport else {
            return cursor;
        };
        let Some(track) = self.track(viewport) else {
            return cursor;
        };
        let bounds = viewport.bounds;
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. }) => {
                state.dragging = cursor.position().is_some_and(|position| {
                    bounds.contains(position) && position.x >= track.x - self.margin
                });
            }
            Event::Mouse(mouse::Event::CursorMoved { .. })
            | Event::Touch(touch::Event::FingerMoved { .. }) => {}
            _ => return cursor,
        }
        if state.dragging
            && let Some(position) = cursor.land().position()
        {
            // 指针从可见滑块映射到 Iced 的原生轨道。按下时必须落在命中区内。
            let relative_y = ((position.y - track.y) / track.height).clamp(0.0, 1.0);
            let y =
                (bounds.y + relative_y * bounds.height).min((bounds.y + bounds.height).next_down());
            cursor + Vector::new(0.0, y - position.y)
        } else {
            cursor
        }
    }

    fn draw(self, state: &ScrollState, renderer: &mut Renderer, bounds: Rectangle) {
        if let Some(viewport) = state.viewport
            && let Some(track) = self.track(viewport)
            && let Some(clip) = track.intersection(&bounds)
        {
            let height = viewport.bounds.height;
            let relative = (viewport.offset / (viewport.content_height - height)).clamp(0.0, 1.0);
            let thumb = (height * height / viewport.content_height)
                .max(2.0)
                .min(height)
                * track.height
                / height;
            renderer.with_layer(clip, |renderer| {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: Rectangle {
                            y: track.y + relative * (track.height - thumb),
                            height: thumb,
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
}

#[derive(Default)]
struct State {
    open: bool,
    modifiers: keyboard::Modifiers,
    scroll: ScrollState,
}

impl State {
    fn close(&mut self) {
        self.open = false;
        self.scroll = ScrollState::default();
    }
}

pub(super) struct Anchored<'a, Message> {
    trigger: Element<'a, ()>,
    content: Option<Content<'a, Message>>,
    build_content: Option<Box<ContentBuilder<'a, Message>>>,
    position: Box<ContentLayout<'a, Message>>,
    on_shortcut: Option<Box<Shortcut<'a, Message>>>,
    enabled: bool,
}
impl<'a, Message> Anchored<'a, Message> {
    pub(super) fn new(
        trigger: Button<'a, ()>,
        content: impl FnOnce(Anchor) -> Content<'a, Message> + 'a,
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
                .map_or_else(widget::Tree::empty, |content| {
                    widget::Tree::new(&content.element)
                }),
        ]
    }

    fn diff(&self, tree: &mut widget::Tree) {
        if !self.enabled {
            tree.state.downcast_mut::<State>().close();
        }
        tree.children[0].diff(&self.trigger);
        if let Some(content) = &self.content {
            tree.children[1].diff(&content.element);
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
        let state = tree.state.downcast_mut::<State>();
        if !state.open {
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
            tree.diff(&content.element);
            self.content = Some(content);
        }
        let content = self.content.as_mut()?;
        Some(overlay::Element::new(Box::new(Panel {
            content: &mut content.element,
            tree,
            state,
            scrollbar: content.scrollbar,
            anchor,
            position: self.position.as_ref(),
            parent_viewport: *viewport,
        })))
    }
}

struct Panel<'a, 'b, Message> {
    content: &'a mut Element<'b, Message>,
    tree: &'a mut widget::Tree,
    state: &'a mut State,
    scrollbar: Option<Scrollbar>,
    anchor: Anchor,
    position: &'a ContentLayout<'b, Message>,
    parent_viewport: Rectangle,
}

impl<Message> Panel<'_, '_, Message> {
    fn update_scrollbar(&mut self, layout: Layout<'_>, renderer: &Renderer) {
        if self.scrollbar.is_some() {
            self.state.scroll.viewport = None;
            self.content.as_widget_mut().operate(
                self.tree,
                layout,
                renderer,
                &mut self.state.scroll,
            );
        }
    }
}

impl<Message> overlay::Overlay<Message, Theme, Renderer> for Panel<'_, '_, Message> {
    fn layout(&mut self, renderer: &Renderer, bounds: Size) -> layout::Node {
        let node = (self.position)(
            self.content.as_widget_mut(),
            self.tree,
            renderer,
            self.anchor,
            bounds,
        );
        self.update_scrollbar(Layout::new(&node), renderer);
        node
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
        if let Some(scrollbar) = self.scrollbar {
            scrollbar.draw(&self.state.scroll, renderer, layout.bounds());
        }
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
        self.update_scrollbar(layout, renderer);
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
            self.state.close();
            shell.capture_event();
            shell.request_redraw();
            shell.invalidate_layout();
            return;
        }
        let mut messages = Vec::new();
        let mut local = Shell::new(&mut messages);
        let content_cursor = self.scrollbar.map_or(cursor, |scrollbar| {
            scrollbar.cursor(&mut self.state.scroll, event, cursor)
        });
        self.content.as_widget_mut().update(
            self.tree,
            event,
            layout,
            content_cursor,
            renderer,
            clipboard,
            &mut local,
            &layout.bounds(),
        );
        forward_requests(&local, shell);
        if local.is_empty() {
            self.update_scrollbar(layout, renderer);
        } else {
            self.state.close();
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
