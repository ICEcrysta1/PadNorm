//! 横向分段按钮和纵向导航，选中底色在按钮之间滑动。

use std::fmt::Display;

use iced::Animation;
use iced::Border;
use iced::Color;
use iced::Element;
use iced::Event;
use iced::Fill;
use iced::Length;
use iced::Padding;
use iced::Pixels;
use iced::Rectangle;
use iced::Renderer;
use iced::Size;
use iced::Theme;
use iced::Vector;
use iced::advanced::Clipboard;
use iced::advanced::Layout;
use iced::advanced::Renderer as _;
use iced::advanced::Shell;
use iced::advanced::Widget;
use iced::advanced::layout;
use iced::advanced::overlay;
use iced::advanced::renderer;
use iced::advanced::widget;
use iced::advanced::widget::Tree;
use iced::advanced::widget::tree;
use iced::mouse;
use iced::widget::Column;
use iced::widget::Container;
use iced::widget::Row;
use iced::widget::container;
use iced::widget::text;
use iced::window;

use crate::button;
use crate::button::Tone;
use crate::style::Style;
use crate::style::Transition;

#[derive(Debug, Clone, Copy)]
pub enum Appearance {
    Inset,
    Tabs,
}

/// 任意数量的选项共享布局；点击已选项仍发送消息，选中结果由调用方决定。
pub fn view<'a, T, Message>(
    palette: impl Into<Style>,
    options: &[T],
    is_selected: impl Fn(T) -> bool,
    on_press: impl Fn(T) -> Option<Message>,
    appearance: Appearance,
) -> Container<'a, Message>
where
    T: Copy + Display + 'a,
    Message: Clone + 'a,
{
    let palette = palette.into();
    let padding = palette.dimensions.segmented_padding;
    let height = match appearance {
        Appearance::Inset => (palette.dimensions.control_height - 2.0 * padding).max(0.0),
        Appearance::Tabs => palette.dimensions.segmented_tab_height,
    };
    let (text_size, line_height) = if matches!(appearance, Appearance::Tabs) {
        (palette.caption_size, palette.caption_line_height)
    } else {
        (palette.text_size, palette.text_line_height)
    };

    let mut selected = Vec::new();
    let buttons = options.iter().copied().enumerate().map(|(index, option)| {
        let text_color = if is_selected(option) {
            selected.push(index);
            palette.text_bright
        } else {
            palette.text
        };
        button::raw(
            container(
                text(option.to_string())
                    .font(palette.font)
                    .size(text_size)
                    .line_height(Pixels(line_height)),
            )
            .center(Fill),
        )
        .width(Fill)
        .height(height)
        .padding(Padding::ZERO)
        .on_press_maybe(on_press(option))
        .style(move |_, status| button::Style {
            text_color: if status == button::Status::Disabled {
                palette.text.scale_alpha(0.45)
            } else {
                text_color
            },
            ..button::Style::default()
        })
        .into()
    });

    container(Element::new(Group {
        buttons: Row::with_children(buttons)
            .spacing(palette.dimensions.segmented_spacing)
            .width(Fill)
            .into(),
        selected,
        background: palette.control_hover,
        hover: Some(palette.control),
        border: Border::default().rounded(palette.segment_radius),
        transition: palette.selection_transition,
    }))
    .width(Fill)
    .padding(padding)
    .style(move |_| container::Style {
        background: match appearance {
            Appearance::Inset => Some(palette.background.into()),
            Appearance::Tabs => Some(palette.panel.into()),
        },
        border: Border::default().rounded(palette.segment_group_radius),
        ..container::Style::default()
    })
}

/// 纵向导航与分段按钮共用选中动画，调用方提供各项的选中状态、内容和消息。
pub fn navigation<'a, Message: Clone + 'a>(
    palette: impl Into<Style>,
    items: impl IntoIterator<Item = (bool, Element<'a, Message>, Message)>,
    padding: impl Into<Padding>,
    spacing: f32,
) -> Element<'a, Message> {
    let palette = palette.into();
    let padding = padding.into();
    let mut selected = Vec::new();
    let buttons = items
        .into_iter()
        .enumerate()
        .map(|(index, (active, content, message))| {
            let button = if active {
                selected.push(index);
                button::raw(content).style(move |_, _| button::Style {
                    text_color: palette.blue_text,
                    ..button::Style::default()
                })
            } else {
                button::view(palette, content, Tone::Text)
            };
            button
                .width(Fill)
                .height(palette.dimensions.control_height)
                .padding(padding)
                .on_press(message)
                .into()
        });
    Element::new(Group {
        buttons: Column::with_children(buttons).spacing(spacing).into(),
        selected,
        background: palette.navigation_background,
        hover: None,
        border: Border {
            color: palette.navigation_background,
            width: palette.dimensions.outline_width,
            radius: palette.button_radius,
        },
        transition: palette.selection_transition,
    })
}

struct Group<'a, Message> {
    buttons: Element<'a, Message>,
    selected: Vec<usize>,
    background: Color,
    hover: Option<Color>,
    border: Border,
    transition: Transition,
}

struct Slide {
    transition: Transition,
    animation: Option<Animation<f32>>,
    offset: f32,
}

impl<Message> Widget<Message, Theme, Renderer> for Group<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Slide>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Slide {
            transition: self.transition,
            animation: None,
            offset: 0.0,
        })
    }

    fn children(&self) -> Vec<Tree> {
        self.buttons.as_widget().children()
    }

    fn diff(&self, tree: &mut Tree) {
        let count = tree.children.len();
        self.buttons.as_widget().diff(tree);
        let slide = tree.state.downcast_mut::<Slide>();
        if tree.children.len() != count
            || self.selected.len() != 1
            || slide.transition != self.transition
        {
            slide.transition = self.transition;
            slide.animation = None;
            slide.offset = 0.0;
        }
    }

    fn size(&self) -> Size<Length> {
        self.buttons.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.buttons.as_widget_mut().layout(tree, renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        self.buttons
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
        self.buttons.as_widget_mut().update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
        if let Event::Window(window::Event::RedrawRequested(now)) = event
            && let &[index] = self.selected.as_slice()
        {
            // 保留连续的选项下标，改选时从当前帧转向，缩放时跟随新的布局。
            let target = index as f32;
            let slide = tree.state.downcast_mut::<Slide>();
            let animation = slide.animation.get_or_insert_with(|| {
                Animation::new(target)
                    .duration(self.transition.duration)
                    .easing(self.transition.easing)
            });
            animation.go_mut(target, *now);
            slide.offset = animation.interpolate_with(std::convert::identity, *now) - target;
            if animation.is_animating(*now) && layout.bounds().intersects(viewport) {
                shell.request_redraw();
            }
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.buttons
            .as_widget()
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn overlay<'a>(
        &'a mut self,
        tree: &'a mut Tree,
        layout: Layout<'a>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'a, Message, Theme, Renderer>> {
        self.buttons
            .as_widget_mut()
            .overlay(tree, layout, renderer, viewport, translation)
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
        if !layout.bounds().intersects(viewport) {
            return;
        }
        let quad = |bounds| renderer::Quad {
            bounds,
            border: self.border,
            ..renderer::Quad::default()
        };
        // 悬停底色在滑块下方，指针经过中间项时不会截断高亮。
        if let Some(color) = self.hover
            && let Some(item) = layout.children().find(|item| cursor.is_over(item.bounds()))
            && self.mouse_interaction(tree, layout, cursor, viewport, renderer)
                == mouse::Interaction::Pointer
        {
            renderer.fill_quad(quad(item.bounds()), color);
        }
        let offset = tree.state.downcast_ref::<Slide>().offset;
        for &index in &self.selected {
            let mut bounds = layout.child(index).bounds();
            if offset != 0.0 {
                let step = layout.child(1).position() - layout.child(0).position();
                bounds = bounds + step * offset;
            }
            renderer.fill_quad(quad(bounds), self.background);
        }
        self.buttons
            .as_widget()
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
    }
}
