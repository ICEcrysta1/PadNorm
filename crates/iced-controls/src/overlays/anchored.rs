//! 锚定弹层的公共状态、事件委托与鼠标隔离；调用方提供内容、定位和自身快捷操作。

use std::cell::Cell;
use std::rc::Rc;

use iced::Animation;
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
use iced::window;

use super::scrollbar::ScrollState;
use super::select::Dropdown;
use crate::interaction::forward_requests;
use crate::style::Transition;

#[derive(Clone, Copy)]
pub(super) struct Anchor {
    pub(super) bounds: Rectangle,
    pub(super) content: Rectangle,
    pub(super) translation: Vector,
    pub(super) opacity: f32,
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
type ContentBuilder<'a, Message> = dyn Fn(Anchor) -> Content<'a, Message> + 'a;

pub(super) struct Content<'a, Message> {
    pub(super) element: Element<'a, Message>,
    pub(super) dropdown: Option<Dropdown>,
}

#[derive(Default)]
struct State {
    open: bool,
    animation: Option<Animation<bool>>,
    opacity: f32,
    modifiers: keyboard::Modifiers,
    scroll: ScrollState,
}

impl State {
    fn open(&mut self, transition: Transition) {
        self.open = true;
        if transition.duration.is_zero() {
            self.animation = None;
            self.opacity = 1.0;
        } else {
            self.animation.get_or_insert_with(|| {
                Animation::new(false)
                    .duration(transition.duration)
                    .easing(transition.easing)
            });
        }
    }

    fn close(&mut self) {
        self.open = false;
        self.scroll = ScrollState::default();
        if self.opacity == 0.0 {
            self.animation = None;
        } else if self.animation.is_none() {
            self.opacity = 0.0;
        }
    }
}

pub(super) struct Anchored<'a, Message> {
    trigger: Element<'a, ()>,
    arrow_progress: Option<Rc<Cell<f32>>>,
    content: Option<Content<'a, Message>>,
    build_content: Box<ContentBuilder<'a, Message>>,
    transition: Transition,
    position: Box<ContentLayout<'a, Message>>,
    on_shortcut: Option<Box<Shortcut<'a, Message>>>,
    enabled: bool,
}
impl<'a, Message> Anchored<'a, Message> {
    pub(super) fn new(
        trigger: Button<'a, ()>,
        enabled: bool,
        transition: Transition,
        content: impl Fn(Anchor) -> Content<'a, Message> + 'a,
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
            trigger: trigger.on_press_maybe(enabled.then_some(())).into(),
            arrow_progress: None,
            content: None,
            build_content: Box::new(content),
            transition,
            position: Box::new(position),
            on_shortcut: None,
            enabled,
        }
    }

    pub(super) fn arrow_progress(mut self, progress: Rc<Cell<f32>>) -> Self {
        self.arrow_progress = Some(progress);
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
        vec![widget::Tree::new(&self.trigger), widget::Tree::empty()]
    }

    fn diff(&self, tree: &mut widget::Tree) {
        if !self.enabled {
            tree.state.downcast_mut::<State>().close();
        }
        tree.children[0].diff(&self.trigger);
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
        let opacity = tree.state.downcast_ref::<State>().opacity;
        let dropdown = self
            .content
            .as_ref()
            .and_then(|content| content.dropdown.as_ref());
        // 方向取自本帧的弹层布局，收起到零时两个方向都回到朝右。
        if let Some(progress) = &self.arrow_progress {
            progress.set(if dropdown.is_some_and(|menu| !menu.down) {
                -opacity
            } else {
                opacity
            });
        }
        let draw = |renderer: &mut Renderer| {
            self.trigger.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                layout,
                cursor,
                viewport,
            );
        };
        if let Some(dropdown) = dropdown
            && opacity > 0.0
            && let Some(clip) = layout.bounds().intersection(viewport)
        {
            dropdown.draw_join(renderer, layout.bounds(), clip);
            // Iced 会先绘制父层，再绘制裁切层。触发器需要在连接处的底色之上。
            renderer.with_layer(clip, draw);
        } else {
            draw(renderer);
        }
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
            // 复用已构建的选项，重新展开时重建焦点和滚动状态。
            tree.children[1] = self
                .content
                .as_ref()
                .map_or_else(widget::Tree::empty, |content| {
                    widget::Tree::new(&content.element)
                });
            state.open(self.transition);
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
        if !state.open && state.opacity == 0.0 {
            tree.children[1] = widget::Tree::empty();
            return None;
        }
        let anchor = Anchor {
            bounds: Rectangle::new(layout.position() + translation, layout.bounds().size()),
            content: layout.child(0).bounds() + translation,
            translation,
            opacity: state.opacity,
        };
        let tree = &mut tree.children[1];
        let content = self.content.get_or_insert_with(|| {
            let content = (self.build_content)(anchor);
            tree.diff(&content.element);
            content
        });
        // 复用缓存的选项时，在首次命中测试之前恢复当前帧的展开进度。
        if let Some(dropdown) = &content.dropdown {
            dropdown.opacity.set(state.opacity);
        }
        Some(overlay::Element::new(Box::new(Panel {
            content: &mut content.element,
            build_content: self.build_content.as_ref(),
            tree,
            state,
            dropdown: content.dropdown.as_mut(),
            anchor,
            position: self.position.as_ref(),
            parent_viewport: *viewport,
        })))
    }
}

struct Panel<'a, 'b, Message> {
    content: &'a mut Element<'b, Message>,
    build_content: &'a ContentBuilder<'b, Message>,
    tree: &'a mut widget::Tree,
    state: &'a mut State,
    dropdown: Option<&'a mut Dropdown>,
    anchor: Anchor,
    position: &'a ContentLayout<'b, Message>,
    parent_viewport: Rectangle,
}

impl<Message> Panel<'_, '_, Message> {
    fn visible(&self, layout: Layout<'_>) -> Rectangle {
        self.dropdown
            .as_deref()
            .map_or(layout.bounds(), |dropdown| {
                dropdown.visible(layout.bounds())
            })
    }

    fn update_scrollbar(&mut self, layout: Layout<'_>, renderer: &Renderer) {
        if self.dropdown.is_some() {
            self.state
                .scroll
                .refresh(self.content.as_widget_mut(), self.tree, layout, renderer);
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
        if let Some(dropdown) = &mut self.dropdown {
            dropdown.down = node.bounds().y >= self.anchor.bounds.y;
        }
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
        let visible = self.visible(layout);
        let draw = |renderer: &mut Renderer, viewport: Rectangle| {
            self.content
                .as_widget()
                .draw(self.tree, renderer, theme, style, layout, cursor, &viewport);
        };
        if let Some(dropdown) = self.dropdown.as_deref() {
            if visible.height <= 0.0 {
                return;
            }
            let frame = Rectangle {
                x: visible.x,
                width: visible.width,
                ..visible.union(&self.anchor.bounds)
            };
            dropdown.frame(renderer, frame, visible);
            let clip = visible.shrink(dropdown.insets);
            if clip.height > 0.0 {
                renderer.with_layer(clip, |renderer| draw(renderer, clip));
                dropdown
                    .scrollbar
                    .draw(&self.state.scroll, renderer, clip, self.state.opacity);
            }
        } else {
            draw(renderer, visible);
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
        if let Event::Window(window::Event::RedrawRequested(now)) = event
            && let Some(animation) = &mut self.state.animation
        {
            animation.go_mut(self.state.open, *now);
            let opacity = animation.interpolate(0.0, 1.0, *now);
            if animation.is_animating(*now) {
                shell.request_redraw();
            } else if !self.state.open {
                self.state.animation = None;
            }
            if opacity != self.state.opacity {
                // 位移、命中范围和内容配色使用同一帧的进度。
                self.state.opacity = opacity;
                self.anchor.opacity = opacity;
                if let Some(dropdown) = &self.dropdown {
                    dropdown.opacity.set(opacity);
                    if opacity == 0.0 {
                        shell.invalidate_layout();
                    }
                } else {
                    *self.content = (self.build_content)(self.anchor).element;
                    self.tree.diff(&*self.content);
                    shell.invalidate_layout();
                }
            }
        }
        // 淡出期间只保留画面，菜单项不能再次发送消息。
        if !self.state.open {
            return;
        }
        let visible = self.visible(layout);
        let outside_press = match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                !cursor.is_over(visible)
            }
            Event::Touch(touch::Event::FingerPressed { position, .. }) => {
                !visible.contains(*position)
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
        let content_cursor = self.dropdown.as_deref().map_or(cursor, |dropdown| {
            let cursor = if cursor.is_over(layout.bounds()) && !cursor.is_over(visible) {
                mouse::Cursor::Unavailable
            } else {
                cursor
            };
            dropdown
                .scrollbar
                .cursor(&mut self.state.scroll, event, cursor)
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
        if (cursor.is_over(visible) && matches!(event, Event::Mouse(_) | Event::Touch(_)))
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
        if !self.state.open || !cursor.is_over(self.visible(layout)) {
            return mouse::Interaction::None;
        }
        // None 会让 Iced 继续查询底层分栏；弹层留白也必须明确占用普通箭头。
        self.content
            .as_widget()
            .mouse_interaction(self.tree, layout, cursor, &layout.bounds(), renderer)
            .max(mouse::Interaction::Idle)
    }
}
