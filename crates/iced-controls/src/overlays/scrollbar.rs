//! 锚定弹层中独立绘制的滚动滑块及其原生滚动状态同步。

use iced::Border;
use iced::Color;
use iced::Event;
use iced::Rectangle;
use iced::Theme;
use iced::Vector;
use iced::advanced::Layout;
use iced::advanced::Renderer as _;
use iced::advanced::Widget;
use iced::advanced::mouse;
use iced::advanced::renderer;
use iced::advanced::widget;
use iced::border::Radius;
use iced::touch;

use crate::render::Renderer;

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
pub(super) struct ScrollState {
    viewport: Option<ScrollViewport>,
    dragging: bool,
}

impl ScrollState {
    pub(super) fn refresh<Message>(
        &mut self,
        content: &mut dyn Widget<Message, Theme, Renderer>,
        tree: &mut widget::Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
    ) {
        self.viewport = None;
        content.operate(tree, layout, renderer, self);
    }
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

    pub(super) fn cursor(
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

    pub(super) fn draw(
        self,
        state: &ScrollState,
        renderer: &mut Renderer,
        bounds: Rectangle,
        opacity: f32,
    ) {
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
                    self.color.scale_alpha(opacity),
                );
            });
        }
    }
}
