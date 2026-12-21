//! 按钮的尺寸、输入事件与绘制。

use std::cell::Cell;

use iced::Event;
use iced::Length;
use iced::Padding;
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
use iced::advanced::widget::Tree;
use iced::mouse;
use iced::touch;
pub use iced::widget::button::Status;
pub use iced::widget::button::Style;
use iced::widget::container;

pub use super::action::MenuTone;
pub use super::action::action;
pub use super::action::badge;
pub use super::action::menu_item;
use super::danger;
pub use super::icon::Caption;
pub use super::icon::caption;
pub use super::icon::compact;
pub use super::icon::icon;
pub use super::list_entry::icon_entry;
pub use super::list_entry::list_entry;
pub use super::list_entry::switch_entry;
pub use super::mapping::mapping;
pub use super::navigation::navigation;
pub(crate) use super::section::section;
pub(crate) use super::selectable::outlined_style;
pub(crate) use super::selectable::selectable_style;
use super::success;
use crate::Element;
use crate::render::Renderer;
use crate::style::Style as ControlStyle;

/// 子操作优先命中。父级统一处理整行背景、按下触发和松手确认。
pub struct Button<'a, Message> {
    content: Element<'a, Message>,
    size: Size<Length>,
    padding: Padding,
    clip: bool,
    style: iced::widget::button::StyleFn<'a, Theme>,
    action: Option<Action<'a, Message>>,
    hovered: bool,
    pub(crate) selected: Cell<bool>,
}

enum Hit {
    Outside,
    Body,
    Child(mouse::Interaction),
}

struct Pressed(bool);

pub(crate) fn is_pressed(tree: &Tree) -> bool {
    tree.tag == widget::tree::Tag::of::<Pressed>() && tree.state.downcast_ref::<Pressed>().0
}

enum Action<'a, Message> {
    Press(Message),
    Release(Message),
    Lazy(Box<dyn Fn() -> Message + 'a>),
}

#[derive(Debug, Clone, Copy)]
pub enum Tone {
    Outline,
    Success,
    Danger,
    Text,
}

pub fn view<'a, Message: 'a>(
    palette: impl Into<ControlStyle>,
    content: impl Into<Element<'a, Message>>,
    tone: Tone,
) -> Button<'a, Message> {
    let palette = palette.into();
    raw(content)
        .width(Length::Shrink)
        .padding(palette.dimensions.button_padding)
        .style(move |_, status| style(palette, tone, status))
}

pub(crate) fn highlighted(status: Status) -> bool {
    matches!(status, Status::Hovered | Status::Pressed)
}

fn style(palette: ControlStyle, tone: Tone, status: Status) -> Style {
    match tone {
        Tone::Outline => selectable_style(palette, false, status),
        Tone::Success => success::style(palette, status),
        Tone::Danger => danger::style(palette, status),
        Tone::Text => super::navigation::style(palette, false, status),
    }
}

pub(crate) fn raw<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
) -> Button<'a, Message> {
    let content = content.into();
    let size = content.as_widget().size_hint();
    Button {
        content,
        size: Size::new(size.width.fluid(), size.height.fluid()),
        padding: Padding::ZERO,
        clip: false,
        style: Box::new(iced::widget::button::primary),
        action: None,
        hovered: false,
        selected: Cell::new(false),
    }
}

impl<'a, Message: 'a> Button<'a, Message> {
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.size.width = width.into();
        self
    }

    pub fn height(mut self, height: impl Into<Length>) -> Self {
        self.size.height = height.into();
        self
    }

    pub fn padding(mut self, padding: impl Into<Padding>) -> Self {
        self.padding = padding.into();
        self
    }

    pub(crate) fn clip(mut self, clip: bool) -> Self {
        self.clip = clip;
        self
    }

    pub fn style(mut self, style: impl Fn(&Theme, Status) -> Style + 'a) -> Self {
        self.style = Box::new(style);
        self
    }

    pub fn on_press(self, message: Message) -> Self {
        self.on_press_maybe(Some(message))
    }

    pub fn on_press_maybe(mut self, message: Option<Message>) -> Self {
        self.action = message.map(Action::Press);
        self
    }

    pub fn on_press_with(mut self, action: impl Fn() -> Message + 'a) -> Self {
        self.action = Some(Action::Lazy(Box::new(action)));
        self
    }

    // 子控件优先拥有指针，禁用按钮也保留命中区，避免点穿到外层列表。
    fn hit_test(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> Hit {
        let over = cursor.is_over(layout.bounds());
        // 已选行的菜单即使移出行外也可保持展开，仍由子操作独占高亮。
        if !over && !self.selected.get() {
            return Hit::Outside;
        }
        let child = self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout.child(0),
            cursor,
            viewport,
            renderer,
        );
        if child != mouse::Interaction::None {
            Hit::Child(child)
        } else if over {
            Hit::Body
        } else {
            Hit::Outside
        }
    }

    /// 可拖动行与窗口操作在松手时确认，移出或移到子操作可取消。
    pub fn on_release(mut self, message: Message) -> Self {
        self.action = Some(Action::Release(message));
        self
    }
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for Button<'_, Message> {
    fn tag(&self) -> widget::tree::Tag {
        if matches!(self.action, Some(Action::Release(_))) {
            widget::tree::Tag::of::<Pressed>()
        } else {
            widget::tree::Tag::stateless()
        }
    }

    fn state(&self) -> widget::tree::State {
        if matches!(self.action, Some(Action::Release(_))) {
            widget::tree::State::new(Pressed(false))
        } else {
            widget::tree::State::None
        }
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.size
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::padded(
            limits,
            self.size.width,
            self.size.height,
            self.padding,
            |limits| {
                self.content
                    .as_widget_mut()
                    .layout(&mut tree.children[0], renderer, limits)
            },
        )
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout.child(0),
                renderer,
                operation,
            );
        });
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
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout.child(0),
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        let Some(action) = &self.action else { return };
        let hovered = matches!(
            self.hit_test(tree, layout, cursor, viewport, renderer),
            Hit::Body
        );
        if matches!(
            event,
            Event::Window(iced::window::Event::RedrawRequested(_))
        ) {
            self.hovered = hovered;
        } else if self.hovered != hovered {
            shell.request_redraw();
        }
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. })
                if hovered && !shell.is_event_captured() =>
            {
                shell.capture_event();
                match action {
                    Action::Press(message) => shell.publish(message.clone()),
                    Action::Lazy(create) => shell.publish(create()),
                    Action::Release(_) => {
                        tree.state.downcast_mut::<Pressed>().0 = true;
                        shell.request_redraw();
                    }
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerLifted { .. }) => {
                if let Action::Release(message) = action
                    && std::mem::take(&mut tree.state.downcast_mut::<Pressed>().0)
                {
                    shell.request_redraw();
                    if hovered && !shell.is_event_captured() {
                        shell.publish(message.clone());
                    }
                    shell.capture_event();
                }
            }
            Event::Window(iced::window::Event::Unfocused)
            | Event::Touch(touch::Event::FingerLost { .. })
                if matches!(action, Action::Release(_)) =>
            {
                tree.state.downcast_mut::<Pressed>().0 = false;
                shell.request_redraw();
            }
            _ => {}
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let Some(visible) = bounds.intersection(viewport) else {
            return;
        };
        let hit = self.hit_test(tree, layout, cursor, viewport, renderer);
        let status = match hit {
            Hit::Body | Hit::Outside if self.selected.get() => Status::Pressed,
            Hit::Body if is_pressed(tree) => Status::Pressed,
            Hit::Body if self.action.is_some() => Status::Hovered,
            _ if self.action.is_some() => Status::Active,
            _ => Status::Disabled,
        };
        let style = (self.style)(theme, status);
        container::draw_background(
            renderer,
            &container::Style {
                background: style.background,
                border: style.border,
                shadow: style.shadow,
                snap: style.snap,
                ..Default::default()
            },
            bounds,
        );
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            &renderer::Style {
                text_color: style.text_color,
            },
            layout.child(0),
            cursor,
            if self.clip { &visible } else { viewport },
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        match self.hit_test(tree, layout, cursor, viewport, renderer) {
            Hit::Outside => mouse::Interaction::None,
            Hit::Child(interaction) => interaction,
            Hit::Body if self.action.is_some() => mouse::Interaction::Pointer,
            Hit::Body => mouse::Interaction::Idle,
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout.child(0),
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: Clone + 'a> From<Button<'a, Message>> for Element<'a, Message> {
    fn from(button: Button<'a, Message>) -> Self {
        Element::new(button)
    }
}

#[cfg(test)]
#[path = "../../tests/src/buttons/button_test.rs"]
mod tests;
