//! 受控开关的轨道、滑块、切换动画与点击交互。

use std::cell::Cell;
use std::rc::Rc;

use iced::Animation;
use iced::Border;
use iced::Event;
use iced::Fill;
use iced::Length;
use iced::Rectangle;
use iced::Size;
use iced::Theme;
use iced::advanced::Clipboard;
use iced::advanced::Layout;
use iced::advanced::Renderer as _;
use iced::advanced::Shell;
use iced::advanced::Widget;
use iced::advanced::layout;
use iced::advanced::renderer;
use iced::advanced::widget::Tree;
use iced::advanced::widget::tree;
use iced::mouse;
use iced::theme::palette::mix;
use iced::window;

use crate::Element;
use crate::button;
use crate::render::Renderer;
use crate::style::Radius;
use crate::style::Style;
use crate::style::Transition;

/// 值由调用方维护；没有消息时轨道和滑块同时进入禁用样式。
pub fn view<'a, Message: Clone + 'a>(
    palette: impl Into<Style>,
    value: bool,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    let palette = palette.into();
    let dimensions = palette.dimensions;
    let padding = dimensions.toggle_padding;
    // 按钮负责交互和轨道绘制，滑块在重绘时为两者提供同一帧的进度。
    let progress = Rc::new(Cell::new(f32::from(value)));
    let thumb = Thumb {
        value,
        transition: palette.toggle_transition,
        size: dimensions.toggle_thumb_size,
        // 滑块内缩后，圆角也要扣除轨道内距，保持内外圆弧同心。
        radius: Radius {
            top_left: (palette.radius.top_left - padding.top).max(0.0),
            top_right: (palette.radius.top_right - padding.top).max(0.0),
            bottom_left: (palette.radius.bottom_left - padding.bottom).max(0.0),
            bottom_right: (palette.radius.bottom_right - padding.bottom).max(0.0),
        },
        progress: Rc::clone(&progress),
    };

    button::raw(Element::new(thumb))
        .width(dimensions.toggle_track_size.width)
        .height(dimensions.toggle_track_size.height)
        .padding(padding)
        .on_press_maybe(on_press)
        .style(move |status| {
            let t = progress.get();
            let disabled = status == button::Status::Disabled;
            let opacity = if disabled { 0.45 } else { 1.0 };
            button::Style {
                background: Some(palette.accent.scale_alpha(t * opacity).into()),
                text_color: if disabled {
                    palette.foreground_secondary
                } else {
                    mix(palette.foreground_secondary, palette.active_thumb, t)
                },
                border: Border {
                    color: if status.highlighted() {
                        palette.outline
                    } else {
                        palette.outline_secondary
                    }
                    .scale_alpha(opacity),
                    width: dimensions.outline_width * (1.0 - t),
                    radius: palette.radius,
                },
                ..button::Style::default()
            }
        })
        .into()
}

struct Thumb {
    value: bool,
    transition: Transition,
    size: Size,
    radius: Radius,
    progress: Rc<Cell<f32>>,
}

impl<Message> Widget<Message, Theme, Renderer> for Thumb {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Animation<bool>>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Animation::new(self.value))
    }

    fn size(&self) -> Size<Length> {
        Size::new(Fill, Fill)
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, Fill, Fill)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            let animation = tree.state.downcast_mut::<Animation<bool>>();
            if animation.value() != self.value {
                *animation = animation
                    .clone()
                    .go(self.value, *now)
                    .duration(self.transition.duration)
                    .easing(self.transition.easing);
            }
            self.progress.set(animation.interpolate(0.0, 1.0, *now));
            if animation.is_animating(*now) && layout.bounds().intersects(viewport) {
                shell.request_redraw();
            }
        }
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        if !bounds.intersects(viewport) {
            return;
        }
        let width = self.size.width.min(bounds.width);
        let height = self.size.height.min(bounds.height);
        renderer.fill_quad(
            renderer::Quad {
                bounds: Rectangle {
                    x: bounds.x + (bounds.width - width) * self.progress.get(),
                    y: bounds.center_y() - height / 2.0,
                    width,
                    height,
                },
                border: Border::default().rounded(self.radius),
                snap: false,
                ..renderer::Quad::default()
            },
            style.text_color,
        );
    }
}

#[cfg(test)]
#[path = "../../tests/src/buttons/toggle_test.rs"]
mod tests;
