//! 左栏和工作区共享一处分隔，页面可在工作区标题下再分出属性。

use std::time::Instant;

use iced_controls::Element;
use iced_controls::interaction::lock_input;
use iced_controls::layout::Expansion;
use iced_controls::layout::Fill;
use iced_controls::layout::Padding;
use iced_controls::layout::Rectangle;
use iced_controls::layout::Size;
use iced_controls::layout::Vector;
use iced_controls::layout::column;
use iced_controls::layout::container;
use iced_controls::layout::pane_grid;
use iced_controls::layout::panel;
use iced_controls::layout::pin;
use iced_controls::layout::responsive;
use iced_controls::layout::rule;
use iced_controls::layout::scrollable;
use iced_controls::layout::space;
use iced_controls::layout::stack;
use iced_controls::style::Style;
use iced_controls::style::Transition;

use crate::ui::app::configuration::WindowLayout;
use crate::ui::app::theme::PANEL_PADDING;
use crate::ui::app::theme::Palette;
use crate::ui::workspace::View;

const BODY_PADDING: f32 = 8.0;
// 保留最长的本地化导航项所需的内容宽度。
pub(super) const MIN_LEFT_WIDTH: f32 = 196.0 + 2.0 * PANEL_PADDING;
pub(super) const MIN_MAIN_WIDTH: f32 = 468.0;
pub(super) const MIN_RIGHT_WIDTH: f32 = 316.0;
const MIN_BODY_WIDTH: f32 = MIN_LEFT_WIDTH + MIN_MAIN_WIDTH + MIN_RIGHT_WIDTH;
pub(super) const MIN_WINDOW_SIZE: Size = Size::new(MIN_BODY_WIDTH + BODY_PADDING, 720.0);

pub(super) fn clamp_widths(mut window: WindowLayout) -> WindowLayout {
    for (width, minimum) in [
        (&mut window.left_width, MIN_LEFT_WIDTH),
        (&mut window.main_width, MIN_MAIN_WIDTH),
        (&mut window.right_width, MIN_RIGHT_WIDTH),
    ] {
        if width.is_finite() {
            *width = width.max(minimum);
        }
    }
    window
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Message {
    Resized(Size),
    Sidebar(f32),
    Properties(f32),
}

#[derive(Clone)]
struct Split {
    state: pane_grid::State<()>,
    second: pane_grid::Pane,
    split: pane_grid::Split,
}

impl Split {
    #[expect(clippy::expect_used, reason = "只拆分同一布局中刚创建的固定窗格")]
    fn new() -> Self {
        let (mut state, first) = pane_grid::State::new(());
        let (second, split) = state
            .split(pane_grid::Axis::Vertical, first, ())
            .expect("初始窗格存在");
        Self {
            state,
            second,
            split,
        }
    }

    fn view<'a, M: Clone + 'a>(
        &'a self,
        palette: Palette,
        bounds: Rectangle,
        resize_minimum: Option<f32>,
        on_resize: impl Fn(f32) -> M + 'a,
        content: impl Fn(bool, Rectangle) -> Element<'a, M>,
    ) -> Element<'a, M> {
        let minimum = resize_minimum.unwrap_or_default();
        let regions = self
            .state
            .layout()
            .pane_regions(0.0, minimum, bounds.size());
        let grid = pane_grid(&self.state, |pane, _, _| {
            let region = regions[&pane] + Vector::new(bounds.x, bounds.y);
            pane_grid::Content::new(content(pane == self.second, region))
        })
        .width(bounds.width)
        .min_size(minimum)
        .style(move |theme| {
            let mut style = pane_grid::default(theme);
            style.hovered_split.color = palette.drag_handle;
            style.picked_split.color = palette.drag_handle;
            style
        });
        if resize_minimum.is_some() {
            grid.on_resize(8, move |event| on_resize(event.ratio))
                .into()
        } else {
            grid.into()
        }
    }
}

#[derive(Clone)]
pub(super) struct Layout {
    outer: Split,
    inner: Split,
    sidebar: Expansion,
    window: WindowLayout,
}

impl Layout {
    pub(super) fn new(window: WindowLayout) -> Self {
        let mut window = clamp_widths(window);
        window.height = window.height.max(MIN_WINDOW_SIZE.height);
        window.left_width = window.left_width.round();
        let mut layout = Self {
            outer: Split::new(),
            inner: Split::new(),
            sidebar: Expansion::default(),
            window,
        };
        layout.sync_splits();
        layout
    }

    pub(super) fn size(&self) -> Size {
        let w = self.window;
        Size::new(
            w.left_width + w.main_width + w.right_width + BODY_PADDING,
            w.height,
        )
    }

    pub(super) fn saved(&self) -> WindowLayout {
        self.window
    }

    pub(super) fn sidebar_visible(&self) -> bool {
        self.sidebar.is_expanded()
    }

    pub(super) fn sidebar_progress(&self) -> f32 {
        self.sidebar.progress()
    }

    pub(super) fn sidebar_moving(&self) -> bool {
        self.sidebar_progress() != f32::from(self.sidebar_visible())
    }

    pub(super) fn toggle_sidebar(&mut self, now: Instant, transition: Transition) {
        self.sidebar.toggle();
        self.advance_sidebar(now, transition);
    }

    pub(super) fn advance_sidebar(&mut self, now: Instant, transition: Transition) {
        self.sidebar.advance(now, transition);
        self.sync_splits();
    }

    // 只改变分隔线的显示位置，收起后留下与右侧相同的窗口留白。
    fn sidebar_width(&self) -> f32 {
        BODY_PADDING + ((self.window.left_width - BODY_PADDING) * self.sidebar_progress()).round()
    }

    fn workspace_width(&self) -> f32 {
        self.size().width - BODY_PADDING - self.sidebar_width()
    }

    fn sync_splits(&mut self) {
        let width = self.size().width - BODY_PADDING;
        self.outer
            .state
            .resize(self.outer.split, self.sidebar_width() / width);
        self.inner.state.resize(
            self.inner.split,
            1.0 - self.window.right_width / self.workspace_width(),
        );
    }

    pub(super) fn update(&mut self, message: Message) {
        let mut width = self.size().width - BODY_PADDING;
        let mut left = self.window.left_width;
        let mut right = self.window.right_width;
        match message {
            Message::Resized(size) => {
                self.window.height = size.height;
                width = (size.width - BODY_PADDING).max(MIN_BODY_WIDTH);
                // 先让正文伸缩，到达下限后才按两侧余量的比例收缩。
                let available = width - MIN_MAIN_WIDTH;
                if left + right > available {
                    let scale = (available - MIN_LEFT_WIDTH - MIN_RIGHT_WIDTH)
                        / (left + right - MIN_LEFT_WIDTH - MIN_RIGHT_WIDTH);
                    left = (MIN_LEFT_WIDTH + (left - MIN_LEFT_WIDTH) * scale)
                        .round()
                        .clamp(MIN_LEFT_WIDTH, (available - MIN_RIGHT_WIDTH).floor());
                    right = available - left;
                }
            }
            Message::Sidebar(ratio) => {
                left = (width * ratio)
                    .round()
                    .clamp(MIN_LEFT_WIDTH, (width - right - MIN_MAIN_WIDTH).floor());
            }
            Message::Properties(ratio) => {
                right = (self.workspace_width() * (1.0 - ratio))
                    .round()
                    .clamp(MIN_RIGHT_WIDTH, width - left - MIN_MAIN_WIDTH);
            }
        }
        self.window.left_width = left;
        self.window.right_width = right;
        self.window.main_width = width - left - right;
        self.sync_splits();
    }

    pub(super) fn view<'a, M: Clone + 'a>(
        &'a self,
        palette: Palette,
        sidebar: impl Fn(Palette) -> Element<'a, M> + 'a,
        page: impl Fn(Palette) -> View<'a, M> + 'a,
        on_message: impl Fn(Message) -> M + Copy + 'a,
    ) -> Element<'a, M> {
        let padding = Padding::ZERO.right(BODY_PADDING).bottom(BODY_PADDING);
        let content = responsive(move |size| {
            // 标题栏按内容撑开，菜单边界从实际标题栏底边起算。
            let bounds = Rectangle {
                x: 0.0,
                y: self.window.height - size.height - padding.bottom,
                width: size.width.max(MIN_BODY_WIDTH),
                height: size.height,
            };
            let progress = self.sidebar_progress();
            let interactive = self.sidebar_visible() && progress == 1.0;
            let grid = self.outer.view(
                palette,
                bounds,
                interactive.then_some(MIN_LEFT_WIDTH),
                move |ratio| on_message(Message::Sidebar(ratio)),
                |workspace, region| {
                    if workspace {
                        return self.workspace(palette, region, page(palette), on_message);
                    }
                    if progress == 0.0 {
                        return space().into();
                    }
                    // 内容保持展开宽度，右沿跟随分隔线，避免文字随动画换行。
                    let bounds = Rectangle {
                        x: region.width - self.window.left_width,
                        width: self.window.left_width,
                        ..region
                    };
                    let content = sidebar(bounded(
                        palette,
                        bounds,
                        Style::from(palette).dimensions.list_padding,
                    ));
                    let mut layers = stack![pin(content).x(bounds.x)];
                    if !interactive {
                        let tint = palette.background.scale_alpha(1.0 - progress);
                        layers = layers.push(
                            container(space().width(Fill).height(Fill))
                                .style(move |_| container::background(tint)),
                        );
                    }
                    lock_input(!interactive, layers)
                },
            );
            // 平铺器可能忽略窗口下限，窄窗口允许横向滚动。
            if size.width < MIN_BODY_WIDTH {
                scrollable(grid).horizontal().into()
            } else {
                grid
            }
        });
        container(content)
            .width(Fill)
            .height(Fill)
            .padding(padding)
            .into()
    }

    pub(super) fn workspace<'a, M: Clone + 'a>(
        &'a self,
        palette: Palette,
        bounds: Rectangle,
        View {
            header,
            body,
            properties,
        }: View<'a, M>,
        on_message: impl Fn(Message) -> M + Copy + 'a,
    ) -> Element<'a, M> {
        let dimensions = Style::from(palette).dimensions;
        let content = responsive(move |size| {
            let area = Rectangle {
                x: bounds.x,
                y: bounds.y + bounds.height - size.height,
                width: size.width,
                height: size.height,
            };
            let Some(properties) = &properties else {
                return body(bounded(palette, area, dimensions.list_padding));
            };
            self.inner.view(
                palette,
                area,
                Some(MIN_RIGHT_WIDTH),
                move |ratio| on_message(Message::Properties(ratio)),
                |property, region| {
                    if !property {
                        return body(bounded(palette, region, dimensions.list_padding));
                    }
                    let line =
                        rule::vertical(dimensions.divider_thickness).style(move |_| rule::Style {
                            color: palette.outline,
                            radius: Default::default(),
                            fill_mode: rule::FillMode::Full,
                            snap: true,
                        });
                    stack![
                        properties(bounded(palette, region, dimensions.property_padding)),
                        line
                    ]
                    .into()
                },
            )
        });
        panel(palette, column![header, content], palette.panel).into()
    }
}

fn bounded(mut palette: Palette, region: Rectangle, padding: f32) -> Palette {
    palette.select_menu_bounds = Some(region.shrink(padding));
    palette
}

#[cfg(test)]
#[path = "../../../tests/src/ui/window/layout_test.rs"]
mod tests;
