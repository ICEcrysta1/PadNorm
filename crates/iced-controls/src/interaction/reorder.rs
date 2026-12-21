//! 保留子项状态的公共排序列表，支持拖动中预览和外部顺序换位动画。

use std::time::Instant;

use iced::Event;
use iced::Fill;
use iced::Length;
use iced::Point;
use iced::Rectangle;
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
use iced::window;

use crate::Element;
use crate::layout::Column;
use crate::render::Renderer;
use crate::style;

const DRAG_DISTANCE: f32 = 4.0;
const LEFT_RELEASED: Event = Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left));

pub enum ReorderDrag<Key, Message> {
    Disabled,
    /// 固定前 `pinned` 行，其余行从行容器内的首个控件开始拖动，松手时提交。
    Enabled {
        pinned: usize,
        on_drop: fn(&Key, &Key) -> Message,
    },
    /// 松手提交后保留预览顺序，等调用方更新顺序。
    Saving,
}

pub fn reorder_column<'a, Key: Clone + Eq + 'static, Message: 'a>(
    palette: impl Into<style::Style>,
    rows: impl IntoIterator<Item = (Key, Element<'a, Message>)>,
    spacing: f32,
    drag: ReorderDrag<Key, Message>,
) -> Element<'a, Message> {
    let (keys, children): (Vec<_>, Vec<_>) = rows.into_iter().unzip();
    Element::new(ReorderColumn {
        keys,
        column: Column::with_children(children).spacing(spacing).width(Fill),
        timing: palette.into().reorder_transition,
        spacing,
        drag,
        original: None,
        frame: None,
    })
}

struct ReorderColumn<'a, Key, Message> {
    keys: Vec<Key>,
    column: Column<'a, Message>,
    timing: style::Transition,
    spacing: f32,
    drag: ReorderDrag<Key, Message>,
    original: Option<layout::Node>,
    frame: Option<layout::Node>,
}

/// 行坐标在控件内更新，父布局只提供列表的位置。
fn row_layout<'a>(
    layout: Layout<'a>,
    frame: &'a Option<layout::Node>,
    original: &'a Option<layout::Node>,
) -> Layout<'a> {
    frame.as_ref().or(original.as_ref()).map_or(layout, |node| {
        Layout::with_offset(layout.position() - Point::ORIGIN, node)
    })
}

impl<Key: Eq, Message> ReorderColumn<'_, Key, Message> {
    fn drag_source(&self, layout: Layout<'_>, cursor: mouse::Cursor) -> Option<&Key> {
        let ReorderDrag::Enabled { pinned, .. } = self.drag else {
            return None;
        };
        self.keys
            .iter()
            .zip(layout.children())
            .skip(pinned)
            .find_map(|(key, row)| {
                row.children()
                    .next()?
                    .children()
                    .next()
                    .filter(|entry| cursor.is_over(entry.bounds()))?;
                Some(key)
            })
    }

    fn drag_slot(&self, layout: Layout<'_>, cursor: mouse::Cursor) -> Option<usize> {
        let ReorderDrag::Enabled { pinned, .. } = self.drag else {
            return None;
        };
        let y = cursor.position_over(layout.bounds())?.y;
        // 用行高重建槽位，避免动画中的临时行坐标改变命中阈值。
        layout
            .children()
            .scan(layout.bounds().y, |top, row| {
                let height = row.bounds().height;
                let distance = (*top + height / 2.0 - y).abs();
                *top += height + self.spacing;
                Some(distance)
            })
            .enumerate()
            .skip(pinned)
            .min_by(|(_, left), (_, right)| left.total_cmp(right))
            .map(|(slot, _)| slot)
    }

    fn drop_message(&self, source: &Key, displayed: &[Key]) -> Option<Message> {
        let ReorderDrag::Enabled { on_drop, .. } = self.drag else {
            return None;
        };
        let target = self
            .keys
            .get(displayed.iter().position(|key| key == source)?)?;
        (source != target).then(|| on_drop(source, target))
    }
}

struct State<Key> {
    keys: Vec<Key>,
    displayed: Vec<Key>,
    positions: Vec<(Key, f32)>,
    held: bool,
    saving: bool,
    drag: Option<Drag<Key>>,
    transition: Option<Transition<Key>>,
}

impl<Key: Clone + Eq> State<Key> {
    fn animate_to(&mut self, order: Vec<Key>, started: Instant) {
        self.transition = Some(Transition {
            from: self.positions.clone(),
            started,
        });
        self.displayed = order;
    }

    fn next_frame(
        &mut self,
        node: &layout::Node,
        spacing: f32,
        timing: style::Transition,
    ) -> Option<layout::Node> {
        let now = Instant::now();
        if !self.held && !self.saving && self.displayed != self.keys {
            self.animate_to(self.keys.clone(), now);
        }
        if self
            .transition
            .as_ref()
            .is_some_and(|motion| now.duration_since(motion.started) >= timing.duration)
        {
            self.transition = None;
        }
        if self.transition.is_none() && self.displayed == self.keys {
            self.positions = self
                .keys
                .iter()
                .cloned()
                .zip(node.children().iter().map(|child| child.bounds().y))
                .collect();
            return None;
        }
        let progress = self.transition.as_ref().map(|motion| {
            let elapsed = now.duration_since(motion.started);
            (
                &motion.from,
                timing
                    .easing
                    .value(elapsed.div_duration_f32(timing.duration)),
            )
        });
        let mut children = node.children().to_vec();
        self.positions.clear();
        let mut target = 0.0;
        for key in &self.displayed {
            #[expect(clippy::expect_used, reason = "刷新列表时展示顺序已与当前键集合对齐")]
            let index = self
                .keys
                .iter()
                .position(|id| id == key)
                .expect("展示顺序中的键必须对应当前列表行");
            let child = &mut children[index];
            let y = progress.map_or(target, |(positions, amount)| {
                let from = positions
                    .iter()
                    .find(|(id, _)| id == key)
                    .map_or(target, |&(_, y)| y);
                from + (target - from) * amount
            });
            child.move_to_mut(Point::new(child.bounds().x, y));
            self.positions.push((key.clone(), y));
            target += child.size().height + spacing;
        }
        Some(layout::Node::with_children(node.size(), children))
    }
}

struct Drag<Key> {
    source: Key,
    origin: Point,
    moved: bool,
}

struct Transition<Key> {
    from: Vec<(Key, f32)>,
    started: Instant,
}

impl<Key: Clone + Eq + 'static, Message> Widget<Message, Theme, Renderer>
    for ReorderColumn<'_, Key, Message>
{
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<State<Key>>()
    }

    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(State {
            keys: self.keys.clone(),
            displayed: self.keys.clone(),
            positions: Vec::new(),
            held: false,
            saving: false,
            drag: None,
            transition: None,
        })
    }

    fn children(&self) -> Vec<widget::Tree> {
        self.column.children()
    }

    fn diff(&self, tree: &mut widget::Tree) {
        let state = tree.state.downcast_mut::<State<Key>>();
        state.saving = matches!(self.drag, ReorderDrag::Saving);
        if state.keys != self.keys {
            let mut previous = std::mem::take(&mut tree.children)
                .into_iter()
                .zip(&state.keys)
                .collect::<Vec<_>>();
            tree.children = self.children();
            for (key, child) in self.keys.iter().zip(&mut tree.children) {
                if let Some(i) = previous.iter().position(|(_, old)| *old == key) {
                    *child = previous.swap_remove(i).0;
                }
            }
            if state.drag.is_some() || !previous.is_empty() || state.keys.len() != self.keys.len() {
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
        let state = tree.state.downcast_mut::<State<Key>>();
        self.frame = state.next_frame(&node, self.spacing, self.timing);
        let frame = self.frame.as_ref().unwrap_or(&node).clone();
        self.original = Some(node);
        frame
    }

    fn operate(
        &mut self,
        tree: &mut widget::Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        self.column.operate(
            tree,
            row_layout(layout, &self.frame, &self.original),
            renderer,
            operation,
        );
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
        let state = tree.state.downcast_mut::<State<Key>>();
        let current_layout = row_layout(layout, &self.frame, &self.original);
        let mut suppress_click = false;
        let mut cancel_press = false;
        let mut advance = false;
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                state.held = true;
                state.drag = self
                    .drag_source(current_layout, cursor)
                    .zip(cursor.position())
                    .map(|(source, origin)| Drag {
                        source: source.clone(),
                        origin,
                        moved: false,
                    });
            }
            Event::Mouse(mouse::Event::CursorMoved { .. })
            | Event::Window(window::Event::RedrawRequested(_)) => {
                if let Some(drag) = &mut state.drag {
                    if !drag.moved
                        && matches!(event, Event::Mouse(_))
                        && cursor
                            .land()
                            .position()
                            .is_some_and(|point| point.distance(drag.origin) >= DRAG_DISTANCE)
                    {
                        drag.moved = true;
                        shell.request_redraw();
                    }
                    if drag.moved
                        && let Some(to) = self.drag_slot(current_layout, cursor)
                        && state.displayed.get(to) != Some(&drag.source)
                        && let Some(from) = self.keys.iter().position(|key| key == &drag.source)
                    {
                        let mut order = self.keys.clone();
                        let source = order.remove(from);
                        order.insert(to, source);
                        state.animate_to(order, Instant::now());
                        shell.request_redraw();
                    }
                }
                advance = matches!(event, Event::Window(_)) && state.transition.is_some();
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | Event::Window(window::Event::Unfocused) => {
                state.held = false;
                if let Some(drag) = state.drag.take() {
                    cancel_press = matches!(event, Event::Window(_));
                    suppress_click = !cancel_press && drag.moved;
                    if suppress_click
                        && cursor.is_over(layout.bounds())
                        && let Some(message) = self.drop_message(&drag.source, &state.displayed)
                    {
                        state.saving = true;
                        shell.publish(message);
                    }
                }
                advance = state.displayed != self.keys;
            }
            _ => {}
        }
        if advance && let Some(node) = &self.original {
            self.frame = state.next_frame(node, self.spacing, self.timing);
            if state.transition.is_some() {
                shell.request_redraw();
            }
        }
        let layout = row_layout(layout, &self.frame, &self.original);
        // 已按下的名称按钮仍需收到松手事件来清理状态，拖动完成时隐去指针以免激活配置。
        if cancel_press {
            self.column.update(
                tree,
                &LEFT_RELEASED,
                layout,
                mouse::Cursor::Unavailable,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        }
        self.column.update(
            tree,
            event,
            layout,
            if suppress_click {
                mouse::Cursor::Unavailable
            } else {
                cursor
            },
            renderer,
            clipboard,
            shell,
            viewport,
        );
        if suppress_click {
            shell.capture_event();
        }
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
        self.column.draw(
            tree,
            renderer,
            theme,
            style,
            row_layout(layout, &self.frame, &self.original),
            cursor,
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
        if matches!(self.drag, ReorderDrag::Enabled { .. })
            && tree.state.downcast_ref::<State<Key>>().drag.is_some()
        {
            return mouse::Interaction::Grabbing;
        }
        self.column.mouse_interaction(
            tree,
            row_layout(layout, &self.frame, &self.original),
            cursor,
            viewport,
            renderer,
        )
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut widget::Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.column.overlay(
            tree,
            row_layout(layout, &self.frame, &self.original),
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
#[path = "../../tests/src/interaction/reorder_test.rs"]
mod tests;
