//! 布局组件、面板、滚动区、字段。

use std::borrow::Cow;
use std::cell::Cell;
use std::cell::RefCell;
use std::rc::Rc;

use iced::Animation;
use iced::Border;
pub use iced::Center;
use iced::Color;
use iced::Event;
pub use iced::Fill;
pub use iced::Length;
pub use iced::Padding;
pub use iced::Pixels;
pub use iced::Point;
use iced::Radians;
pub use iced::Rectangle;
pub use iced::Shrink;
pub use iced::Size;
use iced::Theme;
pub use iced::Transformation;
pub use iced::Vector;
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
pub use iced::alignment;
use iced::gradient;
use iced::mouse;
use iced::time::Instant;
use iced::widget::Rule;
pub use iced::widget::column;
pub use iced::widget::container;
pub use iced::widget::pane_grid;
pub use iced::widget::pin;
pub use iced::widget::responsive;
pub use iced::widget::row;
pub use iced::widget::rule;
pub use iced::widget::scrollable;
pub use iced::widget::space;
pub use iced::widget::stack;
use iced::window;

use crate::Element;
use crate::render::Renderer;
use crate::select;
use crate::style::Style;
use crate::style::Transition;
use crate::text::Text;
use crate::text::caption;
use crate::text::label;

pub type Column<'a, Message> = iced::widget::Column<'a, Message, Theme, Renderer>;
pub type Container<'a, Message> = iced::widget::Container<'a, Message, Theme, Renderer>;

/// 在同一绘图层放置定位控件，后放入的控件优先命中。避免为每个控件清空整窗裁剪蒙版。
pub fn control_layer<'a, Message: 'a>(controls: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    Element::new(ControlLayer(controls))
}

struct ControlLayer<'a, Message>(Vec<Element<'a, Message>>);

impl<Message> Widget<Message, Theme, Renderer> for ControlLayer<'_, Message> {
    fn children(&self) -> Vec<Tree> {
        self.0.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.0);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Fill, Fill)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let children = self
            .0
            .iter_mut()
            .zip(&mut tree.children)
            .map(|(child, state)| child.as_widget_mut().layout(state, renderer, limits))
            .collect();
        layout::Node::with_children(limits.max(), children)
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
        for ((child, state), bounds) in self
            .0
            .iter_mut()
            .rev()
            .zip(tree.children.iter_mut().rev())
            .zip(layout.children().rev())
        {
            child.as_widget_mut().update(
                state, event, bounds, cursor, renderer, clipboard, shell, viewport,
            );
            if shell.is_event_captured() {
                break;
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
        self.0
            .iter()
            .rev()
            .zip(tree.children.iter().rev())
            .zip(layout.children().rev())
            .map(|((child, state), bounds)| {
                child
                    .as_widget()
                    .mouse_interaction(state, bounds, cursor, viewport, renderer)
            })
            .find(|&interaction| interaction != mouse::Interaction::None)
            .unwrap_or_default()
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
        for ((child, state), bounds) in self.0.iter().zip(&tree.children).zip(layout.children()) {
            child
                .as_widget()
                .draw(state, renderer, theme, style, bounds, cursor, viewport);
        }
    }
}

/// 面板的背景和内边距由调用方指定。
pub fn panel<'a, Message: 'a>(
    palette: impl Into<Style>,
    content: impl Into<Element<'a, Message>>,
    background: Color,
) -> Container<'a, Message> {
    let palette = palette.into();
    container(content)
        .width(Fill)
        .height(Fill)
        .style(move |_| container::Style {
            background: Some(background.into()),
            border: Border {
                color: palette.outline,
                width: palette.dimensions.outline_width,
                radius: palette.radius,
            },
            ..container::Style::default()
        })
}

/// 动画跟随折叠项，切换窗格或搜索重建控件树时仍保持当前进度。
#[derive(Clone)]
pub struct Expansion {
    expanded: bool,
    animation: RefCell<Animation<bool>>,
    progress: Cell<f32>,
}

impl Default for Expansion {
    fn default() -> Self {
        Self {
            expanded: true,
            animation: RefCell::new(Animation::new(true)),
            progress: Cell::new(1.0),
        }
    }
}

impl Expansion {
    pub fn is_expanded(&self) -> bool {
        self.expanded
    }

    pub fn toggle(&mut self) {
        self.expanded = !self.expanded;
    }

    pub fn expand(&mut self) {
        self.expanded = true;
    }

    pub fn progress(&self) -> f32 {
        self.progress.get()
    }

    /// 同一帧的箭头和布局共用展开进度，返回是否还需要下一帧。
    pub fn advance(&self, now: Instant, transition: Transition) -> bool {
        let mut animation = self.animation.borrow_mut();
        if transition.duration.is_zero() {
            *animation = Animation::new(self.expanded);
        } else if animation.value() != self.expanded {
            *animation = animation
                .clone()
                .go(self.expanded, now)
                .duration(transition.duration)
                .easing(transition.easing);
        }
        self.progress.set(animation.interpolate(0.0, 1.0, now));
        animation.is_animating(now)
    }
}

/// 未操作的分组默认展开。标题与操作分别接收点击，收起结束后释放子项。
pub fn collapsible<'a, Message: Clone + 'a>(
    palette: impl Into<Style>,
    title: impl Into<Cow<'a, str>>,
    expansion: impl Into<Option<&'a Expansion>>,
    on_toggle: Message,
    action: Option<Element<'a, Message>>,
    content: impl FnOnce() -> Element<'a, Message>,
) -> Column<'a, Message> {
    let palette = palette.into();
    let dim = palette.dimensions;
    let expansion = expansion.into();
    let title = title.into();
    let expanded = expansion.is_none_or(Expansion::is_expanded);
    if let Some(state) = expansion
        && palette.collapse_transition.duration.is_zero()
    {
        state.advance(Instant::now(), palette.collapse_transition);
    }
    let arrow_progress = Rc::new(Cell::new(1.0));
    let header = crate::button::section(palette, title.clone(), &arrow_progress, on_toggle, action);
    let body = Element::new(SectionBody {
        title,
        expansion,
        arrow_progress,
        spacing: dim.section_spacing,
        fade: ScrollFade {
            background: palette.background,
            height: dim.panel_scroll_fade,
        },
        transition: palette.collapse_transition,
        content: (expanded || expansion.is_some_and(|s| s.progress() > 0.0)).then(content),
    });
    column![header, body].width(Fill)
}

struct SectionBody<'a, Message> {
    title: Cow<'a, str>,
    expansion: Option<&'a Expansion>,
    arrow_progress: Rc<Cell<f32>>,
    spacing: f32,
    fade: ScrollFade,
    transition: Transition,
    content: Option<Element<'a, Message>>,
}

struct SectionTitle(String);

impl<Message> SectionBody<'_, Message> {
    fn expanded(&self) -> bool {
        self.expansion.is_none_or(Expansion::is_expanded)
    }

    fn progress(&self) -> f32 {
        self.expansion.map_or(1.0, Expansion::progress)
    }

    fn interactive(&self) -> bool {
        self.expanded() && self.progress() == 1.0
    }
}

impl<Message> Widget<Message, Theme, Renderer> for SectionBody<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<SectionTitle>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(SectionTitle(self.title.to_string()))
    }

    fn children(&self) -> Vec<Tree> {
        self.content.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        // 搜索过滤后，同一位置可能是另一个分组，不能继承原分组的动画或输入状态。
        if tree.state.downcast_ref::<SectionTitle>().0 != self.title {
            tree.children.clear();
            tree.state = self.state();
        }
        tree.diff_children(self.content.as_slice());
    }

    fn size(&self) -> Size<Length> {
        Size::new(Fill, Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let progress = self.progress();
        self.arrow_progress.set(progress);
        // 展开首帧便挂载内容，允许同一操作为新增配置的名称输入框设置焦点。
        if !self.expanded() && progress == 0.0 {
            self.content = None;
            tree.children.clear();
        }
        let Some(content) = &mut self.content else {
            return layout::Node::new(limits.resolve(Fill, Shrink, Size::ZERO));
        };
        // 子项保持原尺寸，下沿跟随下一组移动，整组从标题下方滑入、滑出。
        let child = content.as_widget_mut().layout(
            &mut tree.children[0],
            renderer,
            &limits.shrink(Padding::ZERO.top(self.spacing)),
        );
        let mut size = child.size();
        size.height = (size.height + self.spacing) * progress;
        let offset = size.height - child.size().height;
        layout::Node::with_children(
            limits.resolve(Fill, Shrink, size),
            vec![child.move_to((0.0, offset))],
        )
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
        if let Event::Window(window::Event::RedrawRequested(now)) = event
            && let Some(state) = self.expansion
        {
            let previous = state.progress();
            if state.advance(*now, self.transition) {
                shell.request_redraw();
            }
            // 重排后 Iced 会在同一帧再次派发重绘事件。
            if previous != state.progress() {
                shell.invalidate_layout();
            }
        }
        let interactive = self.interactive();
        let forward = match event {
            Event::Mouse(_) | Event::Touch(_) => interactive,
            Event::Keyboard(_) | Event::InputMethod(_) => self.expanded(),
            Event::Window(_) => true,
        };
        if forward && let Some(content) = &mut self.content {
            content.as_widget_mut().update(
                &mut tree.children[0],
                event,
                layout.child(0),
                if interactive {
                    cursor
                } else {
                    mouse::Cursor::Unavailable
                },
                renderer,
                clipboard,
                shell,
                viewport,
            );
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
        let Some(content) = &self.content else { return };
        let interactive = self.interactive();
        // 仅在折叠动画期间沿高度裁剪，完全展开后保留末行笔画。
        let clip = if interactive {
            crate::render::glyphs::line_viewport(layout.bounds(), *viewport)
        } else {
            layout.bounds().intersection(viewport)
        };
        let Some(clip) = clip else { return };
        let draw = |renderer: &mut Renderer, cursor| {
            content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                layout.child(0),
                cursor,
                &clip,
            );
        };
        if interactive {
            draw(renderer, cursor);
        } else {
            renderer.with_layer(clip, |renderer| draw(renderer, mouse::Cursor::Unavailable));
            // Iced 会将同层的文字和图标绘制在色块上方，渐隐必须单独合成。
            renderer.with_layer(clip, |renderer| {
                let progress = self.progress();
                let bounds = layout.bounds();
                let travel = layout.child(0).bounds().height + self.spacing - bounds.height;
                // 整组淡出，标题下沿的渐隐带随收起距离增长，避免文字被硬切。
                let edge = travel.min(self.fade.height).min(bounds.height);
                let background = self.fade.background;
                let tint = background.scale_alpha(1.0 - progress);
                renderer.fill_quad(
                    renderer::Quad {
                        bounds,
                        ..renderer::Quad::default()
                    },
                    gradient::Linear::new(Radians::PI)
                        .add_stop(0.0, background)
                        .add_stop(edge / bounds.height, tint)
                        .add_stop(1.0, tint),
                );
            });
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
        if self.interactive()
            && let Some(content) = &self.content
        {
            content.as_widget().mouse_interaction(
                &tree.children[0],
                layout.child(0),
                cursor,
                viewport,
                renderer,
            )
        } else {
            mouse::Interaction::None
        }
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        if self.expanded()
            && let Some(content) = &mut self.content
        {
            content.as_widget_mut().operate(
                &mut tree.children[0],
                layout.child(0),
                renderer,
                operation,
            );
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
        if !self.interactive() {
            return None;
        }
        self.content.as_mut()?.as_widget_mut().overlay(
            &mut tree.children[0],
            layout.child(0),
            renderer,
            viewport,
            translation,
        )
    }
}

/// 滑块在右内距中居中。靠面板边缘的轨道端点留出相同距离，其余内距留给内容。
fn panel_scroll_margin(palette: Style, padding: f32) -> f32 {
    (padding - palette.dimensions.scrollbar_width).max(0.0) / 2.0
}

fn panel_scroll_padding(palette: Style, padding: Padding) -> Padding {
    padding.right(padding.right.max(palette.dimensions.scrollbar_width))
}

/// 渐变层与内容共用布局，只在视口外还有内容的方向绘制，不占用面板留白。
struct ScrollFade {
    background: Color,
    height: f32,
}

impl<Message> Widget<Message, Theme, Renderer> for ScrollFade {
    fn size(&self) -> Size<Length> {
        Size::new(Fill, Fill)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, Fill, Fill)
    }

    fn draw(
        &self,
        _: &Tree,
        renderer: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        // Scrollable 传入内容坐标系中的视口，接近首尾时渐变随剩余滚动距离收窄。
        let bounds = layout.bounds();
        let limit = self.height.min(viewport.height / 2.0);
        let end = viewport.y + viewport.height;
        let top = (viewport.y - bounds.y).min(limit);
        let bottom = (bounds.y + bounds.height - end).min(limit);
        for (y, height, angle) in [
            (viewport.y, top, Radians::PI),
            (end - bottom, bottom, Radians(0.0)),
        ] {
            if height > 0.0 {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: Rectangle {
                            y,
                            height,
                            ..bounds
                        },
                        ..renderer::Quad::default()
                    },
                    gradient::Linear::new(angle)
                        .add_stop(0.0, self.background)
                        .add_stop(1.0, self.background.scale_alpha(0.0)),
                );
            }
        }
    }
}

pub fn panel_scroll<'a, Message: 'a>(
    palette: impl Into<Style>,
    content: impl Into<Element<'a, Message>>,
    padding: Padding,
    background: Color,
) -> scrollable::Scrollable<'a, Message, Theme, Renderer> {
    let palette = palette.into();
    let padding = panel_scroll_padding(palette, padding);
    // 原生滚动条在滑块两侧各留一份 margin，整个命中区正好占满右内边距。
    let margin = panel_scroll_margin(palette, padding.right);
    let fade = Element::new(ScrollFade {
        background,
        height: palette.dimensions.panel_scroll_fade,
    });
    scroll_column(
        palette,
        stack![
            container(content).width(Fill).padding(padding),
            container(fade).padding(padding.vertical(0.0)),
        ],
        scrollable::Scrollbar::default().margin(margin),
        palette.outline,
    )
    .height(Fill)
}

pub(crate) fn scroll_column<'a, Message: 'a>(
    palette: Style,
    content: impl Into<Element<'a, Message>>,
    scrollbar: scrollable::Scrollbar,
    thumb: Color,
) -> scrollable::Scrollable<'a, Message, Theme, Renderer> {
    let style = scroll_style(&palette, thumb);
    scrollable(content)
        .style(move |_, _| style)
        .direction(scrollable::Direction::Vertical(
            scrollbar
                .width(palette.dimensions.scrollbar_width)
                .scroller_width(palette.dimensions.scrollbar_width),
        ))
}

/// 面板和 Markdown 的滚动条共用透明轨道，悬停和拖动时保留主题滑块色。
pub(super) fn scroll_style(palette: &Style, thumb: Color) -> scrollable::Style {
    let rail = scrollable::Rail {
        background: None,
        border: Border::default(),
        scroller: scrollable::Scroller {
            background: thumb.into(),
            border: Border::default().rounded(palette.radius),
        },
    };
    scrollable::Style {
        container: container::Style::default(),
        vertical_rail: rail,
        horizontal_rail: rail,
        gap: None,
        auto_scroll: scrollable::AutoScroll {
            background: palette.panel.into(),
            border: Border::default()
                .color(palette.outline)
                .width(palette.dimensions.outline_width)
                .rounded(palette.radius),
            shadow: Default::default(),
            icon: palette.foreground,
        },
    }
}

/// 从面板上下内距中分出与滑块侧边相同的留白，不改变内容起止位置。
pub fn panel_body<'a, Message: 'a>(
    palette: impl Into<Style>,
    content: impl Into<Element<'a, Message>>,
    padding: Padding,
) -> Container<'a, Message> {
    let palette = palette.into();
    let margin = panel_scroll_margin(palette, padding.right);
    let top = padding.top.min(margin);
    let bottom = padding.bottom.min(margin);
    let inner = padding
        .top(padding.top - top)
        .bottom(padding.bottom - bottom);
    container(panel_scroll(palette, content, inner, palette.panel))
        .width(Fill)
        .height(Fill)
        .padding(Padding::ZERO.top(top).bottom(bottom))
}

/// 带可选固定工具条的滚动列表。外框由列表所属工作区绘制。
pub fn list_panel<'a, Message: 'a>(
    palette: impl Into<Style>,
    header: Option<Element<'a, Message>>,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let palette = palette.into();
    let mut padding = Padding::new(palette.dimensions.list_padding);
    if header.is_some() {
        padding.top = 0.0;
    }
    column![header, panel_body(palette, content, padding)].into()
}

/// 可选的固定选区、可滚动的属性和固定底部操作。
pub fn property_panel<'a, Message: 'a>(
    palette: impl Into<Style>,
    header: Option<Element<'a, Message>>,
    content: impl Into<Element<'a, Message>>,
    footer: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let palette = palette.into();
    let insets = panel_scroll_padding(palette, Padding::new(palette.dimensions.property_padding));
    let top = if header.is_some() { 0.0 } else { insets.top };
    column![
        header.map(|item| container(item).padding(insets).width(Fill)),
        panel_body(palette, content, insets.top(top).bottom(0)),
        container(footer)
            .padding(insets.top(palette.dimensions.property_spacing))
            .width(Fill)
    ]
    .width(Fill)
    .height(Fill)
    .into()
}

/// 左侧标题与可选提示保留各自的文字样式，右侧控件垂直居中。
pub fn property_row<'a, Message: 'a>(
    palette: impl Into<Style>,
    title: Text<'a>,
    hint: Option<Text<'a>>,
    control: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let dim = palette.into().dimensions;
    let info = column![title, hint]
        .spacing(dim.compact_spacing)
        .width(Fill);
    row![info, control.into()]
        .spacing(dim.property_spacing)
        .padding(Padding::ZERO.left(dim.button_padding.left))
        .align_y(Center)
        .into()
}

pub fn setting_row<'a, Message: 'a>(
    palette: impl Into<Style>,
    title: impl Into<Cow<'a, str>>,
    hint: impl Into<Cow<'a, str>>,
    control: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let palette = palette.into();
    property_row(
        palette,
        label(palette, title),
        Some(caption(palette, hint)),
        control,
    )
}

pub fn select_row<'a, T, Message>(
    palette: impl Into<Style>,
    title: impl Into<Cow<'a, str>>,
    hint: impl Into<Cow<'a, str>>,
    options: &[T],
    selected: Option<T>,
    on_select: Option<impl Fn(T) -> Message + 'a>,
    label: impl Fn(&T) -> String + 'a,
) -> Element<'a, Message>
where
    T: Clone + PartialEq + 'static,
    Message: Clone + 'a,
{
    let palette = palette.into();
    let control = select::view(palette, options, selected, on_select, label);
    setting_row(palette, title, hint, container(control).width(200))
}

/// 上方标签、下方控件，沿用属性面板的字段间距。
pub fn field<'a, Message: 'a>(
    palette: impl Into<Style>,
    title: &'a str,
    content: impl Into<Element<'a, Message>>,
) -> Column<'a, Message> {
    let palette = palette.into();
    column![
        label(palette, title).color(palette.foreground_secondary),
        content.into(),
    ]
    .spacing(palette.dimensions.field_spacing)
    .width(Fill)
}

pub fn divider<'a>(palette: impl Into<Style>, color: Color) -> Rule<'a> {
    let palette = palette.into();
    rule::horizontal(palette.dimensions.divider_thickness).style(move |_| divider_style(color))
}

pub(super) fn divider_style(color: Color) -> rule::Style {
    rule::Style {
        color,
        radius: Default::default(),
        fill_mode: rule::FillMode::Full,
        snap: true,
    }
}

#[cfg(test)]
#[path = "../../tests/src/components/layout_test.rs"]
mod tests;
