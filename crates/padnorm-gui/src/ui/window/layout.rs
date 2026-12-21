//! 全局导航与工作区共用一处分隔，各页独立调整主区和属性栏。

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

use crate::ui::app::configuration::PageLayout;
use crate::ui::app::configuration::WindowLayout;
use crate::ui::app::theme::PANEL_PADDING;
use crate::ui::app::theme::Palette;
use crate::ui::pages::Page;
use crate::ui::workspace::View;

const BODY_PADDING: f32 = 8.0;
// 保留最长的本地化导航项所需的内容宽度。
pub(super) const MIN_LEFT_WIDTH: f32 = 196.0 + 2.0 * PANEL_PADDING;
pub(super) const MIN_MAIN_WIDTH: f32 = 468.0;
pub(super) const MIN_RIGHT_WIDTH: f32 = 316.0;
const MIN_MAPPING: PageLayout = PageLayout {
    main_width: MIN_MAIN_WIDTH,
    properties_width: MIN_RIGHT_WIDTH,
};
const MIN_PLUGIN: PageLayout = PageLayout {
    main_width: 296.0,
    properties_width: 468.0,
};
const MIN_WORKSPACE_WIDTH: f32 = MIN_MAPPING.width().max(MIN_PLUGIN.width());
const MIN_BODY_WIDTH: f32 = MIN_LEFT_WIDTH + MIN_WORKSPACE_WIDTH;
pub(super) const MIN_WINDOW_SIZE: Size = Size::new(MIN_BODY_WIDTH + BODY_PADDING, 720.0);

impl PageLayout {
    const fn width(self) -> f32 {
        self.main_width + self.properties_width
    }
}

impl WindowLayout {
    // 映射页让手柄图伸缩，插件页让详情伸缩。仅约束副本，保留拖动后的目标宽度。
    fn fitted(mut self, width: f32) -> Self {
        self.mapping.properties_width = self
            .mapping
            .properties_width
            .clamp(MIN_MAPPING.properties_width, width - MIN_MAPPING.main_width);
        self.mapping.main_width = width - self.mapping.properties_width;
        self.plugin.main_width = self
            .plugin
            .main_width
            .clamp(MIN_PLUGIN.main_width, width - MIN_PLUGIN.properties_width);
        self.plugin.properties_width = width - self.plugin.main_width;
        self
    }
}

fn sidebar_width(width: f32, requested: f32) -> f32 {
    requested.round().clamp(
        MIN_LEFT_WIDTH,
        (width - BODY_PADDING - MIN_WORKSPACE_WIDTH).floor(),
    )
}

pub(super) fn clamp_widths(mut window: WindowLayout) -> WindowLayout {
    window.width = window.width.max(MIN_WINDOW_SIZE.width);
    window.sidebar_width = sidebar_width(window.width, window.sidebar_width);
    window.fitted(window.width - BODY_PADDING - window.sidebar_width)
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

    fn resize(&mut self, ratio: f32) {
        self.state.resize(self.split, ratio);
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
    mapping: Split,
    plugin: Split,
    sidebar: Expansion,
    window: WindowLayout,
}

impl Layout {
    pub(super) fn new(window: WindowLayout) -> Self {
        let mut window = clamp_widths(window);
        window.height = window.height.max(MIN_WINDOW_SIZE.height);
        let mut layout = Self {
            outer: Split::new(),
            mapping: Split::new(),
            plugin: Split::new(),
            sidebar: Expansion::default(),
            window,
        };
        layout.sync_splits();
        layout
    }

    pub(super) fn size(&self) -> Size {
        Size::new(self.window.width, self.window.height)
    }

    pub(super) fn saved(&self) -> WindowLayout {
        self.window
            .fitted(self.window.width - BODY_PADDING - self.window.sidebar_width)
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
        BODY_PADDING
            + ((self.window.sidebar_width - BODY_PADDING) * self.sidebar_progress()).round()
    }

    fn workspace_width(&self) -> f32 {
        self.size().width - BODY_PADDING - self.sidebar_width()
    }

    fn sync_splits(&mut self) {
        let width = self.workspace_width();
        let visible = self.window.fitted(width);
        self.outer
            .resize(self.sidebar_width() / (self.window.width - BODY_PADDING));
        self.mapping.resize(visible.mapping.main_width / width);
        self.plugin.resize(visible.plugin.main_width / width);
    }

    pub(super) fn update(&mut self, active: Page, message: Message) {
        let visible = self.workspace_width();
        let expanded = self.sidebar_progress() == 1.0;
        let window = &mut self.window;
        let split = match active {
            Page::Mapping => Some((
                &mut window.mapping.properties_width,
                MIN_MAPPING.properties_width,
                MIN_MAPPING.main_width,
            )),
            Page::Plugin => Some((
                &mut window.plugin.main_width,
                MIN_PLUGIN.main_width,
                MIN_PLUGIN.properties_width,
            )),
            Page::Setting | Page::OtherConfig => None,
        };
        match message {
            Message::Resized(size) => {
                window.height = size.height;
                window.width = size.width.max(MIN_WINDOW_SIZE.width);
                let left = window.sidebar_width;
                window.sidebar_width = sidebar_width(window.width, left);
                if expanded && let Some((fixed, min_fixed, min_flex)) = split {
                    let body = window.width - BODY_PADDING;
                    let required = visible.min(*fixed + min_flex);
                    // 共享工作区已能容纳固定栏时，只需约束导航宽度。
                    if required >= MIN_WORKSPACE_WIDTH && left + required > body {
                        // 伸缩区达到下限后，导航和固定栏按各自余量收缩。
                        let minimum = MIN_LEFT_WIDTH + min_fixed + min_flex;
                        let scale = (body - minimum) / (left + required - minimum);
                        window.sidebar_width = sidebar_width(
                            window.width,
                            MIN_LEFT_WIDTH + (left - MIN_LEFT_WIDTH) * scale,
                        );
                        *fixed = body - window.sidebar_width - min_flex;
                    }
                }
            }
            Message::Sidebar(ratio) => {
                window.sidebar_width =
                    sidebar_width(window.width, (window.width - BODY_PADDING) * ratio);
            }
            Message::Properties(ratio) => {
                if let Some((fixed, min_fixed, min_flex)) = split {
                    let fraction = if active == Page::Plugin {
                        ratio
                    } else {
                        1.0 - ratio
                    };
                    *fixed = (visible * fraction)
                        .round()
                        .clamp(min_fixed, visible - min_flex);
                }
            }
        }
        self.sync_splits();
    }

    pub(super) fn view<'a, M: Clone + 'a>(
        &'a self,
        palette: Palette,
        active: Page,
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
                        return self.workspace(palette, region, active, page(palette), on_message);
                    }
                    if progress == 0.0 {
                        return space().into();
                    }
                    // 内容保持展开宽度，右沿跟随分隔线，避免文字随动画换行。
                    let bounds = Rectangle {
                        x: region.width - self.window.sidebar_width,
                        width: self.window.sidebar_width,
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
        active: Page,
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
            let (split, minimum) = if active == Page::Plugin {
                (&self.plugin, MIN_PLUGIN)
            } else {
                (&self.mapping, MIN_MAPPING)
            };
            split.view(
                palette,
                area,
                Some(minimum.main_width.min(minimum.properties_width)),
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
