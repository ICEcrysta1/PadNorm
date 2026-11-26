//! 保留子项状态的公共列表，指针松开后按最新顺序做线性换位。

use std::time::Duration;
use std::time::Instant;

use iced::Element;
use iced::Event;
use iced::Fill;
use iced::Length;
use iced::Point;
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
use iced::advanced::overlay;
use iced::advanced::renderer;
use iced::advanced::widget;
use iced::mouse;
use iced::widget::Column;
use iced::window;

const DURATION: Duration = Duration::from_millis(160);

pub(in crate::ui) fn reorder_column<'a, Message: 'a>(
    rows: impl IntoIterator<Item = (usize, Element<'a, Message>)>,
    spacing: f32,
) -> Element<'a, Message> {
    let (keys, children): (Vec<_>, Vec<_>) = rows.into_iter().unzip();
    Element::new(Reorder {
        keys,
        column: Column::with_children(children).spacing(spacing).width(Fill),
        spacing,
    })
}

struct Reorder<'a, Message> {
    keys: Vec<usize>,
    column: Column<'a, Message>,
    spacing: f32,
}

struct State {
    keys: Vec<usize>,
    displayed: Vec<usize>,
    positions: Vec<(usize, f32)>,
    held: bool,
    transition: Option<Transition>,
}

struct Transition {
    from: Vec<(usize, f32)>,
    started: Instant,
}

impl<Message> Widget<Message, Theme, Renderer> for Reorder<'_, Message> {
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<State>()
    }

    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(State {
            keys: self.keys.clone(),
            displayed: self.keys.clone(),
            positions: Vec::new(),
            held: false,
            transition: None,
        })
    }

    fn children(&self) -> Vec<widget::Tree> {
        self.column.children()
    }

    fn diff(&self, tree: &mut widget::Tree) {
        let state = tree.state.downcast_mut::<State>();
        if state.keys != self.keys {
            let mut previous = std::mem::take(&mut tree.children)
                .into_iter()
                .zip(state.keys.iter().copied())
                .collect::<Vec<_>>();
            tree.children = self.children();
            for (&key, child) in self.keys.iter().zip(&mut tree.children) {
                if let Some(i) = previous.iter().position(|(_, old)| *old == key) {
                    *child = previous.swap_remove(i).0;
                }
            }
            if !previous.is_empty() || state.keys.len() != self.keys.len() {
                state.displayed.clone_from(&self.keys);
                state.transition = None;
            }
            state.keys.clone_from(&self.keys);
        }
        self.column.diff(tree);
    }

    fn size(&self) -> Size<Length> {
        self.column.size()
    }

    fn layout(
        &mut self,
        tree: &mut widget::Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let node = self.column.layout(tree, renderer, limits);
        let state = tree.state.downcast_mut::<State>();
        let now = Instant::now();
        if !state.held && state.displayed != self.keys {
            state.transition = Some(Transition {
                from: state.positions.clone(),
                started: now,
            });
            state.displayed.clone_from(&self.keys);
        }
        if state
            .transition
            .as_ref()
            .is_some_and(|motion| now.duration_since(motion.started) >= DURATION)
        {
            state.transition = None;
        }
        if state.transition.is_none() && state.displayed == self.keys {
            state.positions = self
                .keys
                .iter()
                .copied()
                .zip(node.children().iter().map(|child| child.bounds().y))
                .collect();
            return node;
        }
        let mut children = node.children().to_vec();
        state.positions.clear();
        let mut target = 0.0;
        for &key in &state.displayed {
            let index = self.keys.iter().position(|&id| id == key).unwrap();
            let child = &mut children[index];
            let y = state.transition.as_ref().map_or(target, |motion| {
                let from = motion
                    .from
                    .iter()
                    .find(|&&(id, _)| id == key)
                    .map_or(target, |&(_, y)| y);
                let progress =
                    now.duration_since(motion.started).as_secs_f32() / DURATION.as_secs_f32();
                from + (target - from) * progress
            });
            child.move_to_mut(Point::new(child.bounds().x, y));
            state.positions.push((key, y));
            target += child.size().height + self.spacing;
        }
        layout::Node::with_children(node.size(), children)
    }

    fn operate(
        &mut self,
        tree: &mut widget::Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        self.column.operate(tree, layout, renderer, operation);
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
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if state.transition.is_some() && cursor.is_over(layout.bounds()) {
                    shell.capture_event();
                    return;
                }
                state.held = true;
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | Event::Window(window::Event::Unfocused) => {
                state.held = false;
                if state.displayed != self.keys {
                    shell.invalidate_layout();
                    shell.request_redraw();
                }
            }
            Event::Window(window::Event::RedrawRequested(_)) if state.transition.is_some() => {
                shell.invalidate_layout();
                shell.request_redraw();
            }
            _ => {}
        }
        self.column.update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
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
        self.column
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
    }

    fn mouse_interaction(
        &self,
        tree: &widget::Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.column
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut widget::Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.column
            .overlay(tree, layout, renderer, viewport, translation)
    }
}
