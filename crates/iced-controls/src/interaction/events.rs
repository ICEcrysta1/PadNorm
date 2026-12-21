//! 共用的输入锁定与控件事件处理结果转发。

pub use iced::Event;
use iced::Length;
use iced::Rectangle;
use iced::Size;
use iced::Theme;
pub use iced::advanced::Clipboard;
use iced::advanced::Layout;
pub use iced::advanced::Shell;
use iced::advanced::Widget;
#[cfg(any(test, feature = "test-support"))]
pub use iced::advanced::clipboard;
use iced::advanced::layout;
use iced::advanced::renderer;
use iced::advanced::widget;
use iced::advanced::widget::Tree;
use iced::advanced::widget::tree;
pub use iced::keyboard;
pub use iced::mouse;
pub use iced::touch;
pub use iced::widget::mouse_area;
pub use iced::widget::operation;
pub use iced::widget::sensor;

use crate::Element;
use crate::render::Renderer;
use crate::style::Style;
use crate::text::caption;

pub fn tooltip<'a, M: 'a>(
    palette: impl Into<Style>,
    content: impl Into<Element<'a, M>>,
    hint: impl Into<std::borrow::Cow<'a, str>>,
) -> Element<'a, M> {
    use iced::widget::container;
    use iced::widget::tooltip;

    let palette = palette.into();
    tooltip(content, caption(palette, hint), tooltip::Position::Bottom)
        .padding(palette.dimensions.popup_padding)
        .gap(palette.dimensions.popup_gap)
        .style(move |_| container::Style {
            background: Some(palette.control.into()),
            border: iced::Border::default().rounded(palette.radius),
            ..Default::default()
        })
        .into()
}

/// 暂停提交输入，继续用原来的控件和状态布局、绘制及处理窗口事件。
pub fn lock_input<'a, Message: 'a>(
    locked: bool,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let content = content.into();
    if locked {
        Element::new(LockedInput(content))
    } else {
        content
    }
}

struct LockedInput<'a, Message>(Element<'a, Message>);

impl<Message> Widget<Message, Theme, Renderer> for LockedInput<'_, Message> {
    fn tag(&self) -> tree::Tag {
        self.0.as_widget().tag()
    }

    fn state(&self) -> tree::State {
        self.0.as_widget().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.0.as_widget().children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.0.as_widget().diff(tree);
    }

    fn size(&self) -> Size<Length> {
        self.0.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.0.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.0.as_widget_mut().layout(tree, renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        self.0
            .as_widget_mut()
            .operate(tree, layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let child = self.0.as_widget_mut();
        match event {
            Event::Window(_) | Event::Keyboard(keyboard::Event::ModifiersChanged(_)) => {
                child.update(
                    tree, event, layout, cursor, renderer, clipboard, shell, viewport,
                );
            }
            Event::Mouse(mouse::Event::ButtonReleased(_))
            | Event::Touch(touch::Event::FingerLifted { .. } | touch::Event::FingerLost { .. }) => {
                // 让已按下的控件结束动作，消费松手产生的输入消息。
                let mut messages = Vec::new();
                let mut local = Shell::new(&mut messages);
                child.update(
                    tree,
                    event,
                    layout,
                    mouse::Cursor::Unavailable,
                    renderer,
                    clipboard,
                    &mut local,
                    viewport,
                );
                forward_requests(&local, shell);
            }
            Event::Mouse(mouse::Event::ButtonPressed(_)) if cursor.is_over(layout.bounds()) => {
                shell.capture_event();
            }
            Event::Touch(touch::Event::FingerPressed { position, .. })
                if layout.bounds().contains(*position) =>
            {
                shell.capture_event();
            }
            // 滚轮留给外层滚动容器，键盘和输入法仍可交给其它分栏。
            _ => {}
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.0
            .as_widget()
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
    }
}

/// 消费控件内部消息时，保留其重绘、布局、输入法和事件处理结果。
pub(crate) fn forward_requests<A, B>(
    source: &iced::advanced::Shell<'_, A>,
    target: &mut iced::advanced::Shell<'_, B>,
) {
    if source.is_event_captured() {
        target.capture_event();
    }
    target.request_redraw_at(source.redraw_request());
    target.request_input_method(source.input_method());
    if source.is_layout_invalid() {
        target.invalidate_layout();
    }
    if source.are_widgets_invalid() {
        target.invalidate_widgets();
    }
}

#[cfg(test)]
#[path = "../../tests/src/interaction/events_test.rs"]
mod tests;
