//! 操作按钮统一使用同一模板，由色调区分用途。

use iced::widget::{Space, button, column, container, image, stack, svg};
use iced::{Border, Color, Element, Length, Padding, Theme, alignment};

use super::super::theme;

/// 小型操作图标共用等比缩放与着色，SVG 轮廓由渲染器抗锯齿。
pub(in crate::ui) fn operation_icon(
    data: &'static [u8],
    size: u32,
    color: Color,
) -> svg::Svg<'static> {
    svg(svg::Handle::from_memory(data))
        .width(size)
        .height(size)
        .style(move |_, _| svg::Style { color: Some(color) })
}

/// 控件共用的图标来源；PNG 与 SVG 使用相同的容纳框并保持宽高比。
#[derive(Clone)]
pub(in crate::ui) enum Icon {
    Svg(svg::Handle),
    Png(image::Handle),
}

impl From<svg::Handle> for Icon {
    fn from(handle: svg::Handle) -> Self {
        Self::Svg(handle)
    }
}

impl Icon {
    pub(in crate::ui) fn view<'a, Message: 'a>(
        self,
        size: u32,
        opacity: f32,
    ) -> Element<'a, Message> {
        match self {
            Self::Svg(handle) => svg(handle)
                .width(size)
                .height(size)
                .content_fit(iced::ContentFit::Contain)
                .opacity(opacity)
                .into(),
            Self::Png(handle) => image(handle)
                .width(size)
                .height(size)
                .content_fit(iced::ContentFit::Contain)
                .opacity(opacity)
                .into(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(in crate::ui) enum Tone {
    Standard,
    Success,
    Outline,
    Accent,
    Navigation,
    Text,
    DangerText,
}

/// 内容可为文字、图标或两者组合；未设置 `on_press` 时由原生按钮禁用。
pub(in crate::ui) fn view<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    tone: Tone,
) -> Button<'a, Message> {
    let content = content.into();
    let size = content.as_widget().size_hint();
    Button {
        content,
        width: size.width.fluid(),
        height: size.height.fluid(),
        padding: if matches!(tone, Tone::Text | Tone::DangerText) {
            [0, 0]
        } else {
            [9, 13]
        }
        .into(),
        on_press: None,
        style: Box::new(move |_, status| style(tone, status)),
    }
}

/// 数值宽度作为最小宽度，内容更长时自然撑宽；Fill 仍沿用父布局分配。
/// 最终组合为原生按钮，交互、禁用和绘制均由 Iced 处理。
pub(in crate::ui) struct Button<'a, Message> {
    content: Element<'a, Message>,
    width: Length,
    height: Length,
    padding: Padding,
    on_press: Option<Message>,
    style: button::StyleFn<'a, Theme>,
}

impl<'a, Message> Button<'a, Message> {
    pub(in crate::ui) fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }

    pub(in crate::ui) fn height(mut self, height: impl Into<Length>) -> Self {
        self.height = height.into();
        self
    }

    pub(in crate::ui) fn padding(mut self, padding: impl Into<Padding>) -> Self {
        self.padding = padding.into();
        self
    }

    pub(in crate::ui) fn on_press(self, message: Message) -> Self {
        self.on_press_maybe(Some(message))
    }

    pub(in crate::ui) fn on_press_maybe(mut self, message: Option<Message>) -> Self {
        self.on_press = message;
        self
    }

    pub(in crate::ui) fn style(
        mut self,
        style: impl Fn(&Theme, button::Status) -> button::Style + 'a,
    ) -> Self {
        self.style = Box::new(style);
        self
    }
}

impl<'a, Message: Clone + 'a> From<Button<'a, Message>> for Element<'a, Message> {
    fn from(value: Button<'a, Message>) -> Self {
        let (content, width) = if let Length::Fixed(width) = value.width {
            (
                column![
                    container(value.content).width(Length::Shrink),
                    Space::new().width((width - value.padding.left - value.padding.right).max(0.0)),
                ]
                .width(Length::Shrink)
                .align_x(alignment::Horizontal::Center)
                .into(),
                Length::Shrink,
            )
        } else {
            (value.content, value.width)
        };
        button(content)
            .width(width)
            .height(value.height)
            .padding(value.padding)
            .on_press_maybe(value.on_press)
            .style(value.style)
            .into()
    }
}

/// 手柄外围的图标映射按钮；选中与待应用互相独立，是否可操作由消息决定。
pub(in crate::ui) fn mapping<'a, Message: Clone + 'a>(
    icon: Icon,
    selected: bool,
    dirty: bool,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    let opacity = if on_press.is_some() { 1.0 } else { 0.4 };
    let icon = container(icon.view(32, opacity)).center(40);
    let button = button(icon)
        .width(40)
        .height(40)
        .padding(0)
        .on_press_maybe(on_press)
        .style(move |_, status| {
            let mut style = style(
                if selected {
                    Tone::Accent
                } else {
                    Tone::Standard
                },
                status,
            );
            if matches!(status, button::Status::Disabled) {
                style.background = Some(theme::PANEL.scale_alpha(opacity).into());
                style.border.color = theme::CONTROL_OUTLINE.scale_alpha(opacity);
            }
            style
        });
    if !dirty {
        return button.into();
    }

    let marker = container(Space::new().width(6).height(6)).style(move |_| container::Style {
        background: Some(theme::WARNING.scale_alpha(opacity).into()),
        border: Border {
            radius: 3.0.into(),
            ..Border::default()
        },
        ..container::Style::default()
    });
    stack![
        button,
        container(marker)
            .width(40)
            .height(40)
            .padding(3)
            .align_x(alignment::Horizontal::Right),
    ]
    .into()
}

pub(super) fn style(tone: Tone, status: button::Status) -> button::Style {
    let (background, hover, outline, text) = match tone {
        Tone::Standard => (
            Some(theme::CONTROL),
            theme::CONTROL_HOVER,
            theme::CONTROL_OUTLINE,
            theme::TEXT_PRIMARY,
        ),
        Tone::Success => (
            Some(theme::SUCCESS),
            theme::SUCCESS_OUTLINE,
            theme::SUCCESS_OUTLINE,
            Color::WHITE,
        ),
        Tone::Outline => (
            None,
            theme::CONTROL,
            theme::CONTROL_OUTLINE,
            theme::TEXT_PRIMARY,
        ),
        Tone::Accent => (
            Some(theme::ACCENT_BACKGROUND),
            theme::ACCENT_BACKGROUND,
            theme::BLUE,
            theme::BLUE_TEXT,
        ),
        Tone::Navigation => (
            Some(theme::NAVIGATION_BACKGROUND),
            theme::NAVIGATION_BACKGROUND,
            theme::NAVIGATION_BACKGROUND,
            theme::BLUE_TEXT,
        ),
        Tone::Text | Tone::DangerText => {
            (None, Color::TRANSPARENT, Color::TRANSPARENT, theme::TEXT)
        }
    };

    let mut style = button::Style {
        background: background.map(Into::into),
        text_color: text,
        border: Border {
            color: outline,
            width: if matches!(tone, Tone::Text | Tone::DangerText) {
                0.0
            } else {
                1.0
            },
            radius: 6.0.into(),
        },
        ..button::Style::default()
    };

    match status {
        button::Status::Hovered | button::Status::Pressed
            if matches!(tone, Tone::Text | Tone::DangerText) =>
        {
            style.text_color = if matches!(tone, Tone::DangerText) {
                theme::DANGER
            } else {
                theme::TEXT_BRIGHT
            };
        }
        button::Status::Hovered => style.background = Some(hover.into()),
        button::Status::Disabled => {
            style.background = style
                .background
                .map(|background| background.scale_alpha(0.5));
            style.text_color = style.text_color.scale_alpha(0.5);
            style.border.color = style.border.color.scale_alpha(0.5);
        }
        button::Status::Active | button::Status::Pressed => {}
    }

    style
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::advanced::{Layout, Shell, clipboard, layout, mouse, renderer, widget};
    use iced::widget::row;
    use iced::{Event, Fill, Point, Rectangle, Renderer, Size};

    #[test]
    #[ignore = "需要GPU的无窗口布局与事件回归"]
    fn minimum_width_fits_translations_and_keeps_native_button_events() {
        let runtime = <iced::executor::Default as iced::executor::Executor>::new().unwrap();
        let renderer = runtime
            .block_on(<Renderer as renderer::Headless>::new(
                theme::FONT,
                theme::TEXT_SIZE.into(),
                Some("wgpu"),
            ))
            .expect("无窗口按钮回归需要可用的GPU");
        let limits = layout::Limits::new(Size::ZERO, Size::new(500.0, 100.0));
        let content = |label| {
            container(
                row![
                    Space::new().width(14).height(14),
                    super::super::caption(label),
                ]
                .spacing(6)
                .align_y(iced::Center),
            )
            .center(Fill)
        };
        for label in [
            crate::i18n::zh_hans::message!(add),
            crate::i18n::zh_hant::message!(add),
            crate::i18n::en::message!(add),
            crate::i18n::ja::message!(add),
            crate::i18n::ko::message!(add),
            crate::i18n::fr::message!(add),
            crate::i18n::de::message!(add),
            "Längeren übersetzten Text hinzufügen",
        ] {
            let mut native: Element<'_, ()> = button(content(label))
                .width(Length::Shrink)
                .height(30)
                .padding([6.5, 14.0])
                .into();
            let mut native_tree = widget::Tree::new(&native);
            let intrinsic = native
                .as_widget_mut()
                .layout(&mut native_tree, &renderer, &limits);
            let mut button: Element<'_, ()> = view(content(label), Tone::Success)
                .width(100)
                .height(30)
                .padding([6.5, 14.0])
                .into();
            let mut tree = widget::Tree::new(&button);
            let node = button.as_widget_mut().layout(&mut tree, &renderer, &limits);
            assert_eq!(
                node.size(),
                Size::new(intrinsic.size().width.max(100.0), 30.0),
                "{label}"
            );
        }
        for (width, padding, enabled, expected) in [
            (Length::Fixed(30.0), 0, false, 30.0),
            (Length::Fixed(30.0), 0, true, 30.0),
            (Fill, 9, true, 500.0),
        ] {
            let mut button: Element<'_, ()> =
                view(Space::new().width(14).height(14), Tone::Standard)
                    .width(width)
                    .height(30)
                    .padding(padding)
                    .on_press_maybe(enabled.then_some(()))
                    .into();
            let mut tree = widget::Tree::new(&button);
            let node = button.as_widget_mut().layout(&mut tree, &renderer, &limits);
            assert_eq!(node.size(), Size::new(expected, 30.0));
            let viewport = Rectangle::with_size(limits.max());
            let mut messages = Vec::new();
            for press in [mouse::Event::ButtonPressed, mouse::Event::ButtonReleased] {
                button.as_widget_mut().update(
                    &mut tree,
                    &Event::Mouse(press(mouse::Button::Left)),
                    Layout::new(&node),
                    mouse::Cursor::Available(Point::new(15.0, 15.0)),
                    &renderer,
                    &mut clipboard::Null,
                    &mut Shell::new(&mut messages),
                    &viewport,
                );
            }
            assert_eq!(messages.len(), usize::from(enabled));
        }
    }
}
