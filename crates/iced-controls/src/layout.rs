//! 布局组件、面板、滚动区、字段与提示行。

use std::borrow::Cow;

use iced::Border;
pub use iced::Center;
use iced::Color;
pub use iced::ContentFit;
use iced::Element;
pub use iced::Fill;
use iced::Font;
pub use iced::Length;
pub use iced::Padding;
pub use iced::Pixels;
pub use iced::Point;
use iced::Radians;
pub use iced::Rectangle;
use iced::Renderer;
pub use iced::Right;
pub use iced::Shrink;
pub use iced::Size;
use iced::Theme;
pub use iced::Transformation;
pub use iced::Vector;
use iced::advanced::Layout;
use iced::advanced::Renderer as _;
use iced::advanced::Widget;
use iced::advanced::layout;
use iced::advanced::renderer;
use iced::advanced::widget::Tree;
pub use iced::alignment;
use iced::font;
use iced::gradient;
use iced::mouse;
pub use iced::widget::Column;
pub use iced::widget::Container;
use iced::widget::Rule;
pub use iced::widget::column;
pub use iced::widget::container;
pub use iced::widget::pane_grid;
pub use iced::widget::pin;
pub use iced::widget::responsive;
pub use iced::widget::row;
use iced::widget::rule;
pub use iced::widget::scrollable;
pub use iced::widget::space;
pub use iced::widget::stack;

use crate::style::Style;
use crate::text::caption;
use crate::text::label;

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

/// 展开状态由调用方持有。标题与尾部操作分别接收点击，折叠时不构建内容。
pub fn collapsible<'a, Message: Clone + 'a>(
    palette: impl Into<Style>,
    title: impl Into<Cow<'a, str>>,
    expanded: bool,
    on_toggle: Message,
    action: Option<Element<'a, Message>>,
    content: impl FnOnce() -> Element<'a, Message>,
) -> Column<'a, Message> {
    let palette = palette.into();
    let dim = palette.dimensions;
    let arrow = palette.section_arrow.map(|svg| {
        let angle = if expanded {
            0.0
        } else {
            -std::f32::consts::FRAC_PI_2
        };
        crate::graphics::operation_icon(svg, dim.section_arrow_size, palette.text)
            .aligned_rotation(Radians(angle))
    });
    let heading = crate::button::view(
        palette,
        row![label(palette, title).color_maybe(None::<Color>), arrow]
            .height(Fill)
            .spacing(dim.section_arrow_spacing)
            .align_y(Center),
        crate::button::Tone::Text,
    )
    .width(Fill)
    .height(dim.control_height)
    .padding(dim.section_padding)
    .on_press(on_toggle);
    let section = column![row![heading, action].align_y(Center)]
        .spacing(dim.section_spacing)
        .width(Fill);
    if expanded {
        section.push(content())
    } else {
        section
    }
}

/// 设备与插件列表共用左侧选中标记，标记随内容高度变化。
pub fn list_entry<'a, Message: 'a>(
    palette: impl Into<Style>,
    selected: bool,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let palette = palette.into();
    stack![
        container(content)
            .width(Fill)
            .padding(palette.dimensions.entry_padding),
        rule::vertical(palette.dimensions.entry_marker_width).style(move |_| rule::Style {
            color: if selected {
                palette.blue
            } else {
                palette.outline
            },
            radius: Default::default(),
            fill_mode: rule::FillMode::Full,
            snap: false,
        }),
    ]
    .into()
}

/// 映射与插件属性共用选中项摘要。
pub fn selection_summary<'a, Message: 'a>(
    palette: impl Into<Style>,
    icon: Element<'a, Message>,
    title: impl Into<Cow<'a, str>>,
    detail: Option<impl Into<Cow<'a, str>>>,
) -> Element<'a, Message> {
    let palette = palette.into();
    let mut text = column![
        label(palette, title)
            .font(Font {
                weight: font::Weight::Medium,
                ..palette.font
            })
            .color(palette.blue_text),
    ]
    .spacing(palette.dimensions.summary_text_spacing)
    .width(Fill);
    if let Some(detail) = detail {
        text = text.push(caption(palette, detail));
    }
    container(
        row![icon, text]
            .spacing(palette.dimensions.summary_spacing)
            .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding(palette.dimensions.summary_padding)
    .style(move |_| container::Style {
        background: Some(palette.accent_background.into()),
        border: Border {
            radius: palette.radius,
            ..Border::default()
        },
        ..container::Style::default()
    })
    .into()
}

/// 滚动条轨道透明，滑块在所有交互状态下使用统一的主题颜色和圆角。
pub(super) fn scrollable_style(
    palette: impl Into<Style>,
    iced_theme: &iced::Theme,
    status: scrollable::Status,
) -> scrollable::Style {
    let palette = palette.into();
    let mut style = scrollable::default(iced_theme, status);
    style.vertical_rail.background = None;
    style.horizontal_rail.background = None;
    style.vertical_rail.scroller.background = palette.drag_handle.into();
    style.vertical_rail.scroller.border.radius = palette.radius;
    style.horizontal_rail.scroller.background = palette.drag_handle.into();
    style.horizontal_rail.scroller.border.radius = palette.radius;
    style
}

/// 返回面板外层给滚动区的留白，以及扣除该留白后的内容间距。
pub fn panel_scroll_insets(palette: impl Into<Style>, padding: f32) -> (f32, f32) {
    let inset = palette.into().dimensions.panel_scroll_inset;
    (inset, (padding - inset).max(0.0))
}

fn panel_scroll_gutter(palette: Style) -> f32 {
    palette.dimensions.scrollbar_width + 2.0 * palette.dimensions.panel_scroll_inset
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
) -> scrollable::Scrollable<'a, Message> {
    let palette = palette.into();
    let padding = padding.right(padding.right.max(panel_scroll_gutter(palette)));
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
        scrollable::Scrollbar::default().margin(palette.dimensions.panel_scroll_inset),
    )
    .height(Fill)
}

pub(super) fn scroll_column<'a, Message: 'a>(
    palette: Style,
    content: impl Into<Element<'a, Message>>,
    scrollbar: scrollable::Scrollbar,
) -> scrollable::Scrollable<'a, Message> {
    scrollable(content)
        .style(move |theme, status| scrollable_style(palette, theme, status))
        .direction(scrollable::Direction::Vertical(
            scrollbar
                .width(palette.dimensions.scrollbar_width)
                .scroller_width(palette.dimensions.scrollbar_width),
        ))
}

pub fn list_panel<'a, Message: 'a>(
    palette: impl Into<Style>,
    header: impl Into<Element<'a, Message>>,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let palette = palette.into();
    let padding = palette.dimensions.list_padding;
    let (scroll_inset, content_inset) = panel_scroll_insets(palette, padding);
    panel(
        palette,
        column![
            container(header).padding([0.0, padding]),
            panel_scroll(
                palette,
                content,
                Padding::ZERO.bottom(content_inset).left(padding),
                palette.panel,
            ),
        ]
        .spacing(palette.dimensions.list_spacing)
        .padding(Padding::ZERO.top(padding).bottom(scroll_inset)),
        palette.panel,
    )
    .into()
}

/// 右栏固定标题、选中项和页脚，仅中间的详情滚动并显示渐变。
pub fn property_panel<'a, Message: 'a>(
    palette: impl Into<Style>,
    header: impl Into<Element<'a, Message>>,
    content: impl Into<Element<'a, Message>>,
    footer: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let palette = palette.into();
    let padding = palette.dimensions.property_padding;
    let insets = Padding::new(padding).right(panel_scroll_gutter(palette));
    column![
        container(header).padding(insets).width(Fill),
        panel_scroll(palette, content, Padding::ZERO.left(padding), palette.panel),
        container(footer)
            .padding(insets.top(palette.dimensions.property_spacing))
            .width(Fill)
    ]
    .width(Fill)
    .height(Fill)
    .into()
}

/// 上方标签、下方控件，沿用属性面板的字段间距。
pub fn field<'a, Message: 'a>(
    palette: impl Into<Style>,
    title: &'a str,
    content: impl Into<Element<'a, Message>>,
) -> Column<'a, Message> {
    let palette = palette.into();
    column![label(palette, title).color(palette.text), content.into(),]
        .spacing(palette.dimensions.field_spacing)
        .width(Fill)
}

pub fn divider<'a>(palette: impl Into<Style>) -> Rule<'a> {
    let palette = palette.into();
    rule::horizontal(palette.dimensions.divider_thickness).style(move |_| rule::Style {
        color: palette.outline,
        radius: Default::default(),
        fill_mode: rule::FillMode::Full,
        snap: true,
    })
}

/// 属性面板反复出现的未保存提示，不自行推断页面是否已修改。
pub fn notice<'a, Message: 'a>(
    palette: impl Into<Style>,
    message: &'a str,
    detail: &'a str,
) -> Column<'a, Message> {
    let palette = palette.into();
    let size = palette.dimensions.notice_dot_size;
    let dot = container(space().width(size).height(size)).style(move |_| container::Style {
        background: Some(palette.warning.into()),
        border: Border {
            radius: palette.radius,
            ..Border::default()
        },
        ..container::Style::default()
    });
    column![
        row![dot, caption(palette, message).color(palette.warning_text),]
            .spacing(palette.dimensions.notice_title_spacing)
            .align_y(alignment::Vertical::Center),
        caption(palette, detail),
    ]
    .spacing(palette.dimensions.notice_detail_spacing)
}
