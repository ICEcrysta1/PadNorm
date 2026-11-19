//! 通用归一化曲线预览；曲线采样和边界语义由调用页面提供。

use iced::advanced::{
    Clipboard, Layout, Renderer as _, Shell, Widget,
    graphics::{color, mesh, mesh::Renderer as _},
    layout, renderer,
    widget::{Tree, tree},
};
use iced::widget::{column, container, row};
use iced::{
    Border, Color, Element, Event, Fill, Length, Point, Rectangle, Renderer, Size, Theme,
    Transformation, Vector, mouse, window,
};

use super::super::theme;
use super::caption;

pub(in crate::ui) fn curve_preview<Message: 'static>(
    points: Vec<[f64; 2]>,
    markers: Vec<[f64; 2]>,
    digital: Vec<[f64; 2]>,
    boundaries: [f64; 2],
    legends: [String; 2],
    on_drag: Option<impl Fn(usize, [Option<f64>; 2]) -> Option<Message> + 'static>,
) -> Element<'static, Message> {
    let [start_legend, end_legend] = legends;
    let graph = Element::new(Plot {
        points,
        markers,
        digital,
        boundaries,
        on_drag,
    });
    container(
        column![
            row![
                caption(i18n!(mapping_curve_output)).width(Fill),
                caption("100%")
            ],
            graph,
            row![
                caption("0").width(Fill),
                caption(i18n!(mapping_curve_input))
            ],
            row![
                caption(start_legend).color(theme::warning()).width(Fill),
                caption(end_legend).color(theme::blue_text()),
            ],
        ]
        .spacing(8)
        .width(Fill),
    )
    .padding(12)
    .width(Fill)
    .style(|_| container::Style {
        background: Some(theme::background().into()),
        border: Border {
            color: theme::control_outline(),
            width: 1.0,
            radius: 6.0.into(),
        },
        ..container::Style::default()
    })
    .into()
}

const MARKER_RADIUS: f32 = 2.5;
const MARKER_HIT_RADIUS: f32 = 7.0;

struct Plot<F> {
    points: Vec<[f64; 2]>,
    markers: Vec<[f64; 2]>,
    digital: Vec<[f64; 2]>,
    boundaries: [f64; 2],
    on_drag: Option<F>,
}

struct Drag {
    index: usize,
    offset: Vector,
    cursor: Point,
}

fn plot_area(bounds: Rectangle) -> Rectangle {
    let side = (bounds.width - MARKER_RADIUS * 2.0).max(0.0);
    Rectangle::new(
        bounds.position() + Vector::new(MARKER_RADIUS, MARKER_RADIUS),
        Size::new(side, side),
    )
}

fn project(area: Rectangle, [x, y]: [f64; 2]) -> Point {
    area.position() + Vector::new(x as f32 * area.width, (1.0 - y as f32) * area.height)
}

impl<F> Plot<F> {
    fn marker_at(&self, area: Rectangle, point: Point) -> Option<usize> {
        self.markers
            .iter()
            .copied()
            .enumerate()
            .map(|(index, marker)| (index, project(area, marker).distance(point)))
            .filter(|(_, distance)| *distance <= MARKER_HIT_RADIUS)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(index, _)| index)
    }
}

impl<Message, F: Fn(usize, [Option<f64>; 2]) -> Option<Message>> Widget<Message, Theme, Renderer>
    for Plot<F>
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Option<Drag>>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(None::<Drag>)
    }

    fn diff(&self, tree: &mut Tree) {
        let drag = tree.state.downcast_mut::<Option<Drag>>();
        if self.on_drag.is_none()
            || drag
                .as_ref()
                .is_some_and(|drag| drag.index >= self.markers.len())
        {
            *drag = None;
        }
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        let width = limits.max().width;
        layout::Node::new(Size::new(width, width))
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let Some(on_drag) = &self.on_drag else {
            return;
        };
        let drag = tree.state.downcast_mut::<Option<Drag>>();
        let bounds = layout.bounds();
        let area = plot_area(bounds);
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                *drag = cursor
                    .position_over(bounds)
                    .filter(|point| viewport.contains(*point))
                    .and_then(|point| {
                        let index = self.marker_at(area, point)?;
                        Some(Drag {
                            index,
                            offset: project(area, self.markers[index]) - point,
                            cursor: point,
                        })
                    });
                if drag.is_some() {
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if let Some(drag) = drag {
                    if area.width > 0.0
                        && let Some(point) = cursor.land().position()
                    {
                        let target = point + drag.offset;
                        let position = [
                            (point.x != drag.cursor.x)
                                .then_some(f64::from((target.x - area.x) / area.width)),
                            (point.y != drag.cursor.y)
                                .then_some(f64::from(1.0 - (target.y - area.y) / area.height)),
                        ];
                        drag.cursor = point;
                        if let Some(message) = on_drag(drag.index, position) {
                            shell.publish(message);
                        }
                    }
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | Event::Window(window::Event::Unfocused) => {
                if drag.take().is_some() {
                    shell.capture_event();
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        _: &Renderer,
    ) -> mouse::Interaction {
        if self.on_drag.is_some() {
            if tree.state.downcast_ref::<Option<Drag>>().is_some() {
                return mouse::Interaction::Grabbing;
            }
            let bounds = layout.bounds();
            if cursor.position_over(bounds).is_some_and(|point| {
                viewport.contains(point) && self.marker_at(plot_area(bounds), point).is_some()
            }) {
                return mouse::Interaction::Grab;
            }
        }
        mouse::Interaction::None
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
        let bounds = layout.bounds();
        if bounds.width <= MARKER_RADIUS * 2.0 || !bounds.intersects(viewport) {
            return;
        }
        let area = plot_area(bounds);
        let side = area.width;
        let origin = area.position();
        let position = |point| project(area, point);
        let [start, end] = self.boundaries.map(|x| position([x, 1.0]).x);
        let mut rect = |x, y, width, height, color: Color| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x,
                        y,
                        width,
                        height,
                    },
                    ..renderer::Quad::default()
                },
                color,
            );
        };
        let [right, bottom] = [origin.x + side, origin.y + side];
        rect(
            origin.x,
            origin.y,
            start - origin.x,
            side,
            theme::warning().scale_alpha(0.15),
        );
        rect(
            end,
            origin.y,
            right - end,
            side,
            theme::curve().scale_alpha(0.10),
        );
        for fraction in [0.25, 0.5, 0.75, 1.0] {
            let grid = theme::control_outline().scale_alpha(0.55);
            rect(origin.x + fraction * side - 0.5, origin.y, 1.0, side, grid);
            rect(origin.x, origin.y + fraction * side - 0.5, side, 1.0, grid);
        }
        rect(origin.x - 0.5, origin.y, 1.0, side, theme::axis());
        rect(origin.x, bottom - 0.5, side, 1.0, theme::axis());
        for (x, color) in [(start, theme::warning()), (end, theme::blue_text())] {
            for offset in (0..side.ceil() as u32).step_by(10) {
                let height = ((side - offset as f32).max(0.0)).min(5.0);
                rect(x - 0.5, origin.y + offset as f32, 1.0, height, color);
            }
        }

        // 每一帧直接提交少量顶点，避开大尺寸动态图像的异步纹理上传。
        let mut buffers = mesh::Indexed {
            vertices: Vec::new(),
            indices: Vec::new(),
        };
        stroke(
            &mut buffers,
            self.digital.iter().copied().map(position),
            theme::blue_text().scale_alpha(0.55),
        );
        stroke(
            &mut buffers,
            self.points.iter().copied().map(position),
            theme::curve(),
        );
        for center in self.markers.iter().copied().map(position) {
            let diameter = MARKER_RADIUS * 2.0;
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle::new(
                        center - Vector::new(MARKER_RADIUS, MARKER_RADIUS),
                        Size::new(diameter, diameter),
                    ),
                    border: Border {
                        radius: MARKER_RADIUS.into(),
                        ..Border::default()
                    },
                    ..renderer::Quad::default()
                },
                theme::curve(),
            );
        }
        if !buffers.indices.is_empty() {
            renderer.draw_mesh(mesh::Mesh::Solid {
                buffers,
                transformation: Transformation::IDENTITY,
                clip_bounds: bounds,
            });
        }
    }
}

fn stroke(
    buffers: &mut mesh::Indexed<mesh::SolidVertex2D>,
    points: impl Iterator<Item = Point>,
    tint: Color,
) {
    let mut points: Vec<_> = points.collect();
    points.dedup();
    if points.len() < 2 {
        return;
    }
    let tint = color::pack(tint);
    let base = buffers.vertices.len() as u32;
    let normal = |a: Point, b: Point| {
        let delta = b - a;
        Vector::new(-delta.y, delta.x) / delta.x.hypot(delta.y)
    };
    for (index, &point) in points.iter().enumerate() {
        let offset = if index == 0 {
            normal(point, points[1])
        } else if index + 1 == points.len() {
            normal(points[index - 1], point)
        } else {
            let a = normal(points[index - 1], point);
            let b = normal(point, points[index + 1]);
            (a + b) / (1.0 + a.x * b.x + a.y * b.y).max(0.5)
        };
        for end in [point + offset, point - offset] {
            buffers.vertices.push(mesh::SolidVertex2D {
                position: [end.x, end.y],
                color: tint,
            });
        }
        if index > 0 {
            let i = base + index as u32 * 2;
            buffers.indices.extend([i - 2, i - 1, i, i, i - 1, i + 1]);
        }
    }
}
