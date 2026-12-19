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
    let dimensions = palette.dimensions;
    let padding = dimensions.segmented_padding;
    let height = (dimensions.control_height - 2.0 * padding).max(0.0);
    let (width, inset) = match appearance {
        Appearance::Inset => (Length::Fill, Padding::ZERO),
        Appearance::Tabs => (Length::Shrink, dimensions.tab_padding),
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
                    .size(palette.text_size)
                    .wrapping(text::Wrapping::None)
                    .line_height(Pixels(palette.text_line_height)),
            )
            .center_x(width)
            .center_y(Fill)
            .clip(true),
        )
        .width(width)
        .height(height)
        // 页签先按文字的实际宽度布局，横向内距由整组分享剩余空间。
        .padding(Padding::ZERO.top(inset.top).bottom(inset.bottom))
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
            .spacing(dimensions.segmented_spacing)
            .width(width)
            .into(),
        tab_padding: inset,
        selected,
        background: palette.control_hover,
        hover: palette.control,
        border: Border::default().rounded(palette.segment_radius),
        transition: palette.selection_transition,
    }))
    .width(width)
    .padding(padding)
    .style(move |_| container::Style {
        background: Some(palette.background.into()),
        border: Border::default().rounded(palette.radius),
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
                    text_color: palette.text_bright,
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
        tab_padding: Padding::ZERO,
        selected,
        background: palette.control_hover,
        hover: palette.control,
        border: Border::default().rounded(palette.radius),
        transition: palette.selection_transition,
    })
}

struct Group<'a, Message> {
    buttons: Element<'a, Message>,
    tab_padding: Padding,
    selected: Vec<usize>,
    background: Color,
    hover: Color,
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
        let row = self.buttons.as_widget_mut().layout(tree, renderer, limits);
        let count = row.children().len() as f32;
        let padding = self.tab_padding.left + self.tab_padding.right;
        let free = limits.max().width - row.size().width;
        if padding == 0.0 || free <= 0.0 || count == 0.0 {
            return row;
        }
        // 保留调用方指定的左右比例。按钮的命中、悬停和选中动画共用扩展后的边界。
        let extra = padding.min(free / count);
        let offset = Vector::new(extra * self.tab_padding.left / padding, 0.0);
        let children = row
            .children()
            .iter()
            .enumerate()
            .map(|(index, button)| {
                let bounds = button.bounds();
                let content = button
                    .children()
                    .iter()
                    .cloned()
                    .map(|node| node.translate(offset))
                    .collect();
                layout::Node::with_children(Size::new(bounds.width + extra, bounds.height), content)
                    .move_to((bounds.x + index as f32 * extra, bounds.y))
            })
            .collect();
        layout::Node::with_children(
            Size::new(row.size().width + extra * count, row.size().height),
            children,
        )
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
        if let Some(item) = layout.children().find(|item| cursor.is_over(item.bounds()))
            && self.mouse_interaction(tree, layout, cursor, viewport, renderer)
                == mouse::Interaction::Pointer
        {
            renderer.fill_quad(quad(item.bounds()), self.hover);
        }
        let offset = tree.state.downcast_ref::<Slide>().offset;
        for &index in &self.selected {
            let mut bounds = layout.child(index).bounds();
            if offset != 0.0 {
                // 标签按内容取宽，位置和宽度都沿实际相邻选项插值。
                let last = tree.children.len() - 1;
                let position = (index as f32 + offset).clamp(0.0, last as f32);
                let left = position as usize;
                let a = layout.child(left).bounds();
                let b = layout.child((left + 1).min(last)).bounds();
                let t = position - left as f32;
                bounds = a + (b.position() - a.position()) * t;
                bounds.width += (b.width - a.width) * t;
                bounds.height += (b.height - a.height) * t;
            }
            renderer.fill_quad(quad(bounds), self.background);
        }
        self.buttons
            .as_widget()
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
    }
}
