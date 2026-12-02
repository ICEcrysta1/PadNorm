use std::cell::Cell;

use iced::Element;
use iced::Event;
use iced::Point;
use iced::Rectangle;
use iced::Renderer;
use iced::Size;
use iced::Theme;
use iced::Vector;
use iced::advanced::Layout;
use iced::advanced::Shell;
use iced::advanced::clipboard;
use iced::advanced::layout;
use iced::advanced::overlay;
use iced::advanced::renderer::Headless;
use iced::advanced::widget::Tree;
use iced::mouse;
use iced::widget::text_input;

use crate::layout::space;
use crate::style::Icon;
use crate::style::Style;

pub(super) type TextInputState =
    text_input::State<<Renderer as iced::advanced::text::Renderer>::Paragraph>;

pub(super) struct IconProbe<'a>(pub(super) &'a Cell<Option<(u32, f32)>>);

impl Icon for IconProbe<'_> {
    fn view<'a, Message: 'a>(self, size: u32, opacity: f32) -> Element<'a, Message> {
        self.0.set(Some((size, opacity)));
        space().into()
    }
}

pub(super) fn headless_renderer() -> Renderer {
    let runtime = iced::executor::Default::new().expect("无窗口回归测试需要 Iced 执行器");
    let style = Style::default();
    runtime
        .block_on(<Renderer as Headless>::new(
            style.font,
            style.text_size.into(),
            Some("wgpu"),
        ))
        .expect("无窗口回归测试需要可用的 GPU")
}

pub(super) struct View<'a, Message> {
    element: Element<'a, Message>,
    tree: Tree,
    pub(super) node: layout::Node,
    viewport: Rectangle,
}

impl<'a, Message> View<'a, Message> {
    pub(super) fn new(
        mut element: Element<'a, Message>,
        renderer: &Renderer,
        size: Size,
        origin: Point,
    ) -> Self {
        let mut tree = Tree::new(&element);
        let node = element
            .as_widget_mut()
            .layout(&mut tree, renderer, &layout::Limits::new(Size::ZERO, size))
            .move_to(origin);
        Self {
            element,
            tree,
            node,
            viewport: Rectangle::new(Point::ORIGIN, size),
        }
    }

    pub(super) fn update(
        &mut self,
        renderer: &Renderer,
        event: Event,
        cursor: Point,
    ) -> (Vec<Message>, bool) {
        let mut messages = Vec::new();
        let mut shell = Shell::new(&mut messages);
        self.element.as_widget_mut().update(
            &mut self.tree,
            &event,
            Layout::new(&self.node),
            mouse::Cursor::Available(cursor),
            renderer,
            &mut clipboard::Null,
            &mut shell,
            &self.viewport,
        );
        let captured = shell.is_event_captured();
        (messages, captured)
    }

    pub(super) fn overlay(
        &mut self,
        renderer: &Renderer,
    ) -> Option<overlay::Element<'_, Message, Theme, Renderer>> {
        self.element.as_widget_mut().overlay(
            &mut self.tree,
            Layout::new(&self.node),
            renderer,
            &self.viewport,
            Vector::ZERO,
        )
    }
}
