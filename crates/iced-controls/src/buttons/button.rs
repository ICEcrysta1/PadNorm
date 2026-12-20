//! 按钮构造、状态外观及带指示标记的图标按钮。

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
use iced::alignment;
use iced::mouse;
use iced::touch;
pub use iced::widget::button::Status;
pub use iced::widget::button::Style;
use iced::widget::container;
use iced::widget::stack;

use crate::Element;
use crate::graphics::Icon;
use crate::layout::space;
use crate::render::Renderer;
use crate::style::Style as ControlStyle;

/// 普通按钮按下即提交，不保留等待松手的按压状态。
pub struct Button<'a, Message> {
    content: Element<'a, Message>,
    size: Size<Length>,
    padding: Padding,
    clip: bool,
    style: iced::widget::button::StyleFn<'a, Theme>,
    action: Option<Action<'a, Message>>,
    hovered: bool,
}

enum Action<'a, Message> {
    Message(Message),
    Lazy(Box<dyn Fn() -> Message + 'a>),
}

#[derive(Debug, Clone, Copy)]
pub enum Tone {
    Standard,
    Success,
    Icon,
    WarningOutline,
    Outline,
    Accent,
    Text,
    Menu,
    ListEntry,
}

/// 默认按内容取宽，调用方指定尺寸、样式和点击消息。
pub fn view<'a, Message: 'a>(
    palette: impl Into<ControlStyle>,
    content: impl Into<Element<'a, Message>>,
    tone: Tone,
) -> Button<'a, Message> {
    let palette = palette.into();
    raw(content)
        .width(Length::Shrink)
        .padding(if matches!(tone, Tone::Text | Tone::ListEntry) {
            palette.dimensions.text_button_padding
        } else {
            palette.dimensions.button_padding
        })
        .style(move |_, status| style(palette, tone, status))
}

/// 小图标按钮只在悬浮时显示圆形底色，点击范围始终为完整的正方形。
pub fn compact<'a, Message: 'a>(
    palette: impl Into<ControlStyle>,
    icon: impl Into<Element<'a, Message>>,
    size: f32,
) -> Button<'a, Message> {
    let palette = palette.into();
    raw(container(icon).center(size))
        .padding(Padding::ZERO)
        .style(move |_, status| compact_style(palette, size, status))
}

/// 需要松开确认的按钮在按住期间也保持悬浮高亮。
pub(crate) fn highlighted(status: Status) -> bool {
    matches!(status, Status::Hovered | Status::Pressed)
}

fn compact_style(palette: ControlStyle, size: f32, status: Status) -> Style {
    let hovered = highlighted(status);
    Style {
        background: hovered.then_some(palette.control.into()),
        text_color: if hovered {
            palette.text_primary
        } else {
            palette.secondary
        },
        border: Border::default().rounded(size / 2.0),
        ..Style::default()
    }
}

/// 手柄外围的图标映射按钮；选中与待应用互相独立，是否可操作由消息决定。
pub fn mapping<'a, Message: Clone + 'a>(
    palette: impl Into<ControlStyle>,
    icon: Icon,
    selected: bool,
    dirty: bool,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    let palette = palette.into();
    let dimensions = palette.dimensions;
    let size = dimensions.mapping_button_size;
    let opacity = if on_press.is_some() { 1.0 } else { 0.4 };
    let icon = container(icon.view(dimensions.mapping_icon_size, opacity)).center(size);
    let button = raw(icon)
        .width(size)
        .height(size)
        .padding(Padding::ZERO)
        .on_press_maybe(on_press)
        .style(move |_, status| {
            let mut style = style(
                palette,
                if selected {
                    Tone::Accent
                } else {
                    Tone::Standard
                },
                status,
            );
            if matches!(status, Status::Disabled) {
                style.background = Some(palette.panel.scale_alpha(opacity).into());
                style.border.color = palette.control_outline.scale_alpha(opacity);
            }
            style
        });
    if !dirty {
        return button.into();
    }
    let marker = container(
        space()
            .width(dimensions.indicator_size)
            .height(dimensions.indicator_size),
    )
    .style(move |_| container::Style {
        background: Some(palette.warning.scale_alpha(opacity).into()),
        border: Border {
            radius: palette.radius,
            ..Border::default()
        },
        ..container::Style::default()
    });
    stack![
        button,
        container(marker)
            .width(size)
            .height(size)
            .padding(dimensions.indicator_inset)
            .align_x(alignment::Horizontal::Right),
    ]
    .into()
}

fn style(palette: ControlStyle, tone: Tone, status: Status) -> Style {
    let (background, outline, text) = match tone {
        Tone::Standard => (
            Some(palette.control),
            palette.control_outline,
            palette.text_primary,
        ),
        Tone::Success => (
            Some(palette.success),
            Color::TRANSPARENT,
            palette.success_foreground,
        ),
        Tone::Icon => (None, palette.control_outline, palette.secondary),
        Tone::WarningOutline => (None, palette.warning, palette.warning_text),
        Tone::Outline => (None, palette.control_outline, palette.text_primary),
        Tone::Accent => (
            Some(palette.accent_background),
            palette.blue,
            palette.blue_text,
        ),
        Tone::Menu | Tone::ListEntry => (None, Color::TRANSPARENT, palette.text_primary),
        Tone::Text => (None, Color::TRANSPARENT, palette.secondary),
    };

    let mut style = Style {
        background: background.map(Into::into),
        text_color: text,
        border: Border {
            color: outline,
            width: if outline == Color::TRANSPARENT {
                0.0
            } else {
                palette.dimensions.outline_width
            },
            radius: palette.radius,
        },
        ..Style::default()
    };

    if highlighted(status) {
        match tone {
            Tone::Text => style.text_color = palette.text_bright,
            Tone::Standard => style.border.color = palette.outline,
            Tone::Success => style.background = Some(palette.success_outline.into()),
            Tone::Icon => {
                style.background = Some(palette.control.into());
                style.border.width = 0.0;
                style.text_color = palette.text_bright;
            }
            Tone::WarningOutline | Tone::Outline | Tone::Menu => {
                style.background = Some(palette.control.into());
            }
            Tone::Accent | Tone::ListEntry => {}
        }
    } else if status == Status::Disabled {
        style.background = style
            .background
            .map(|background| background.scale_alpha(0.5));
        style.text_color = palette.secondary;
        style.border.color = style.border.color.scale_alpha(0.5);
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
        style: Box::new(iced::widget::button::primary),
        action: None,
        hovered: false,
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
        self.action = message.map(Action::Message);
        self
    }

    pub fn on_press_with(mut self, action: impl Fn() -> Message + 'a) -> Self {
        self.action = Some(Action::Lazy(Box::new(action)));
        self
    }

    /// 拖动候选和窗口控制键需要允许按下后移出取消，交给 Iced 的松手判定。
    #[expect(clippy::disallowed_methods, reason = "复用 Iced 的松手确认和取消判定")]
    pub fn on_release(
        self,
        message: Message,
    ) -> iced::widget::Button<'a, Message, Theme, Renderer> {
        iced::widget::Button::new(self.content)
            .width(self.size.width)
            .height(self.size.height)
            .padding(self.padding)
            .clip(self.clip)
            .style(self.style)
            .on_press(message)
    }
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for Button<'_, Message> {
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
        let hovered = cursor.is_over(layout.bounds());
        if matches!(
            event,
            Event::Window(iced::window::Event::RedrawRequested(_))
        ) {
            self.hovered = hovered;
        } else if self.hovered != hovered {
            shell.request_redraw();
        }
        if hovered
            && !shell.is_event_captured()
            && matches!(
                event,
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                    | Event::Touch(touch::Event::FingerPressed { .. })
            )
        {
            shell.capture_event();
            shell.publish(match action {
                Action::Message(message) => message.clone(),
                Action::Lazy(create) => create(),
            });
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
        let status = if self.action.is_none() {
            Status::Disabled
        } else if cursor.is_over(bounds) {
            Status::Hovered
        } else {
            Status::Active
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
        _: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Rectangle,
        _: &Renderer,
    ) -> mouse::Interaction {
        if self.action.is_some() && cursor.is_over(layout.bounds()) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::None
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
