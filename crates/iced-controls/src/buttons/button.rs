//! 按钮的尺寸、状态配色、输入事件与绘制。

use std::cell::Cell;

use iced::Background;
use iced::Border;
use iced::Color;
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
use iced::theme::palette::mix;
use iced::touch;
pub use iced::widget::button::Style;
use iced::widget::container;

pub use super::action::MenuTone;
pub use super::action::action;
pub use super::action::badge;
pub use super::action::menu_item;
pub use super::icon::Caption;
pub use super::icon::caption;
pub use super::icon::compact;
pub use super::icon::icon;
pub use super::list_entry::IconEntryKind;
pub use super::list_entry::icon_entry;
pub use super::list_entry::list_entry;
pub use super::list_entry::switch_entry;
pub use super::mapping::mapping;
pub use super::navigation::navigation;
pub(crate) use super::section::section;
use crate::Element;
use crate::render::Renderer;
use crate::style::Style as ControlStyle;

/// 子操作优先命中。父级统一处理整行背景、按下触发和松手确认。
pub struct Button<'a, Message> {
    content: Element<'a, Message>,
    size: Size<Length>,
    padding: Padding,
    clip: bool,
    style: Box<dyn Fn(Status) -> Style + 'a>,
    action: Option<Action<'a, Message>>,
    last_status: Cell<Status>,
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
    Icon,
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
        .style(move |status| style(palette, tone, status))
}

/// 按下仅在持有指针时有效，选中由控件的值或菜单展开状态决定。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    Disabled,
    Idle,
    Hovered,
    Pressed,
    Selected,
    /// 行尾操作持有指针或菜单。行仍保留自己的底色，正文让出前景高亮。
    Child {
        selected: bool,
    },
}

impl Status {
    pub(crate) fn highlighted(self) -> bool {
        matches!(self, Self::Hovered | Self::Pressed | Self::Selected)
    }

    pub(crate) fn foreground(self, palette: ControlStyle) -> Color {
        if self.highlighted() {
            palette.foreground
        } else {
            palette.foreground_secondary
        }
    }
}

/// 行尾子操作只接管前景高亮，父行保持悬浮或选中底色。
pub(crate) fn navigation_style(palette: ControlStyle, status: Status) -> Style {
    Style {
        background: match status {
            Status::Selected | Status::Child { selected: true } => Some(palette.control.into()),
            Status::Hovered | Status::Pressed | Status::Child { selected: false } => {
                Some(palette.control_hover.into())
            }
            Status::Idle | Status::Disabled => None,
        },
        text_color: status.foreground(palette),
        border: Border::default().rounded(palette.radius),
        ..Style::default()
    }
}

fn style(palette: ControlStyle, tone: Tone, status: Status) -> Style {
    let mut style = navigation_style(palette, status);
    match tone {
        Tone::Outline => {
            if status != Status::Selected {
                style.border.color = palette.outline_secondary;
                style.border.width = palette.dimensions.outline_width;
            }
        }
        Tone::Success => {
            let (fill, text) = if status == Status::Disabled {
                (palette.success_inactive, palette.foreground_secondary)
            } else {
                (palette.success, palette.foreground)
            };
            style.background = Some(fill.into());
            style.text_color = text;
        }
        Tone::Danger => {
            style.background = None;
            style.border.color = if status.highlighted() {
                palette.danger
            } else {
                palette.danger_inactive
            };
            style.border.width = palette.dimensions.outline_width;
        }
        Tone::Icon => style.background = status.highlighted().then_some(palette.control.into()),
    }
    style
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
        style: Box::new(|_| Style::default()),
        action: None,
        last_status: Cell::new(Status::Idle),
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

    pub(crate) fn selected(self, selected: bool) -> Self {
        self.selected.set(selected);
        self
    }

    pub(crate) fn style(mut self, style: impl Fn(Status) -> Style + 'a) -> Self {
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
        if !layout.bounds().intersects(viewport) {
            return Hit::Outside;
        }
        // 行尾菜单展开时，指针移出行外仍由菜单触发按钮持有交互。
        let child = self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout.child(0),
            cursor,
            viewport,
            renderer,
        );
        if child != mouse::Interaction::None {
            Hit::Child(child)
        } else if cursor.is_over(layout.bounds()) {
            Hit::Body
        } else {
            Hit::Outside
        }
    }

    fn status(&self, tree: &Tree, hit: &Hit) -> Status {
        let selected = self.selected.get();
        match hit {
            Hit::Child(_) => Status::Child { selected },
            _ if selected => Status::Selected,
            Hit::Body if is_pressed(tree) => Status::Pressed,
            Hit::Body if self.action.is_some() => Status::Hovered,
            _ if self.action.is_some() => Status::Idle,
            _ => Status::Disabled,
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
        let hit = self.hit_test(tree, layout, cursor, viewport, renderer);
        if !matches!(
            event,
            Event::Window(iced::window::Event::RedrawRequested(_))
        ) && self.last_status.get() != self.status(tree, &hit)
            && layout.bounds().intersects(viewport)
        {
            shell.request_redraw();
        }
        let Some(action) = &self.action else { return };
        let hovered = matches!(hit, Hit::Body);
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
        let status = self.status(tree, &hit);
        self.last_status.set(status);
        let mut style = (self.style)(status);
        // 子操作与父行底色相同时，在内层底色中混入少量前景色，保留按钮边界。
        if status.highlighted()
            && let Some(Background::Color(fill)) = style.background
            && renderer.button_background == Some(fill)
        {
            style.background = Some(mix(fill, style.text_color, 0.01).into());
        }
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
        let parent = renderer.button_background;
        renderer.button_background = match style.background {
            Some(Background::Color(fill)) => Some(fill),
            _ => None,
        };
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
        renderer.button_background = parent;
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
