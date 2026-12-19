//! 通用归一化曲线预览；曲线采样和边界语义由调用页面提供。

use iced::Border;
use iced::Color;
use iced::Element;
use iced::Event;
use iced::Fill;
use iced::Length;
use iced::Point;
use iced::Rectangle;
use iced::Renderer;
use iced::Size;
use iced::Theme;
use iced::Transformation;
use iced::Vector;
use iced::advanced::Clipboard;
use iced::advanced::Layout;
use iced::advanced::Renderer as _;
use iced::advanced::Shell;
use iced::advanced::Widget;
use iced::advanced::graphics::color;
use iced::advanced::graphics::geometry;
use iced::advanced::graphics::geometry::Renderer as _;
use iced::advanced::graphics::mesh;
use iced::advanced::graphics::mesh::Renderer as _;
use iced::advanced::layout;
use iced::advanced::renderer;
use iced::advanced::widget::Tree;
use iced::advanced::widget::tree;
use iced::mouse;
use iced::widget::column;
use iced::widget::container;
use iced::widget::row;
use iced::window;

use crate::render::strip_outline;
use crate::style::Style;
use crate::text::caption;

pub fn preview<Message: 'static>(
    palette: impl Into<Style>,
    labels: [std::borrow::Cow<'static, str>; 4],
    points: Vec<[f64; 2]>,
    markers: Vec<(usize, [f64; 2])>,
    digital: Vec<[f64; 2]>,
    boundaries: [f64; 2],
    on_drag: Option<impl Fn(usize, MarkerEdit) -> Message + 'static>,
) -> Element<'static, Message> {
    let palette = palette.into();
    let [output, minimum, maximum, output_maximum] = labels;
    let graph = Element::new(Plot {
        palette,
        points,
        markers,
        digital,
        boundaries,
        on_drag,
    });
    container(
        column![
            row![
                caption(palette, output).width(Fill),
                caption(palette, output_maximum)
            ],
            graph,
            row![
                caption(palette, minimum).width(Fill),
                caption(palette, maximum)
            ],
        ]
        .spacing(palette.dimensions.curve_spacing)
        .width(Fill),
    )
    .padding(palette.dimensions.curve_padding)
    .width(Fill)
    .style(move |_| container::Style {
        background: Some(palette.background.into()),
        border: Border {
            color: palette.control_outline,
            width: palette.dimensions.outline_width,
            radius: palette.radius,
        },
        ..container::Style::default()
    })
    .into()
}

const MARKER_HIT_RADIUS: f32 = 7.0;
const REMOVE_DISTANCE: f32 = 24.0;

pub enum MarkerEdit {
    Move([Option<f64>; 2]),
    Remove,
}

struct Plot<F> {
    palette: Style,
    points: Vec<[f64; 2]>,
    markers: Vec<(usize, [f64; 2])>,
    digital: Vec<[f64; 2]>,
    boundaries: [f64; 2],
    on_drag: Option<F>,
}

struct Drag {
    id: usize,
    offset: Vector,
    cursor: Point,
    outside: bool,
}

fn plot_area(bounds: Rectangle, marker_size: f32) -> Rectangle {
    let side = (bounds.width - marker_size).max(0.0);
    let inset = marker_size / 2.0;
    Rectangle::new(
        bounds.position() + Vector::new(inset, inset),
        Size::new(side, side),
    )
}

fn project(area: Rectangle, [x, y]: [f64; 2]) -> Point {
    area.position() + Vector::new(x as f32 * area.width, (1.0 - y as f32) * area.height)
}

impl<F> Plot<F> {
    fn marker_at(&self, area: Rectangle, point: Point) -> Option<(usize, Point)> {
        let hit_radius = MARKER_HIT_RADIUS.max(self.palette.dimensions.curve_marker_size / 2.0);
        self.markers
            .iter()
            .copied()
            .map(|(id, marker)| (id, project(area, marker)))
            .filter(|(_, center)| center.distance(point) <= hit_radius)
            .min_by(|a, b| a.1.distance(point).total_cmp(&b.1.distance(point)))
    }
}

impl<Message, F: Fn(usize, MarkerEdit) -> Message> Widget<Message, Theme, Renderer> for Plot<F> {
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
                .is_some_and(|drag| !self.markers.iter().any(|&(id, _)| id == drag.id))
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
        let area = plot_area(bounds, self.palette.dimensions.curve_marker_size);
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                *drag = cursor
                    .position_over(bounds)
                    .filter(|point| viewport.contains(*point))
                    .and_then(|point| {
                        let (id, center) = self.marker_at(area, point)?;
                        Some(Drag {
                            id,
                            offset: center - point,
                            cursor: point,
                            outside: false,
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
                        let outside = !bounds.expand(REMOVE_DISTANCE).contains(point);
                        if outside != drag.outside {
                            drag.outside = outside;
                            shell.request_redraw();
                        }
                        if !outside && point != drag.cursor {
                            let target = point + drag.offset;
                            let position = [
                                (point.x != drag.cursor.x)
                                    .then_some(f64::from((target.x - area.x) / area.width)),
                                (point.y != drag.cursor.y)
                                    .then_some(f64::from(1.0 - (target.y - area.y) / area.height)),
                            ];
                            shell.publish(on_drag(drag.id, MarkerEdit::Move(position)));
                        }
                        drag.cursor = point;
                    }
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if let Some(drag) = drag.take() {
                    let outside = cursor.land().position().map_or(drag.outside, |point| {
                        !bounds.expand(REMOVE_DISTANCE).contains(point)
                    });
                    if outside {
                        shell.publish(on_drag(drag.id, MarkerEdit::Remove));
                    }
                    shell.capture_event();
                    shell.request_redraw();
                }
            }
            Event::Window(window::Event::Unfocused) if drag.is_some() => {
                *drag = None;
                shell.request_redraw();
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        _: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
        _: &Renderer,
    ) -> mouse::Interaction {
        if self.on_drag.is_some() && tree.state.downcast_ref::<Option<Drag>>().is_some() {
            return mouse::Interaction::Grabbing;
        }
        mouse::Interaction::None
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let palette = self.palette;
        let bounds = layout.bounds();
        let marker_size = if self.markers.is_empty() {
            0.0
        } else {
            palette.dimensions.curve_marker_size
        };
        if bounds.width <= marker_size || !bounds.intersects(viewport) {
            return;
        }
        let area = plot_area(bounds, marker_size);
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
        let right = origin.x + side;
        rect(
            origin.x,
            origin.y,
            start - origin.x,
            side,
            palette.warning.scale_alpha(0.15),
        );
        rect(
            end,
            origin.y,
            right - end,
            side,
            palette.curve.scale_alpha(0.10),
        );
        for fraction in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let grid = if fraction == 0.0 || fraction == 1.0 {
                palette.control_outline
            } else {
                palette.control
            };
            let offset = fraction * (side - 1.0).max(0.0);
            rect(origin.x + offset, origin.y, 1.0, side, grid);
            rect(origin.x, origin.y + offset, side, 1.0, grid);
        }
        for (x, color) in [(start, palette.warning), (end, palette.blue_text)] {
            if x <= origin.x || x >= right {
                continue;
            }
            for offset in (0..side.ceil() as u32).step_by(10) {
                let height = (side - offset as f32).clamp(0.0, 5.0);
                rect(x - 0.5, origin.y + offset as f32, 1.0, height, color);
            }
        }

        let digital_tint = palette.blue_text.scale_alpha(0.55);
        let mut buffers = mesh::Indexed {
            vertices: Vec::new(),
            indices: Vec::new(),
        };
        stroke(
            &mut buffers,
            self.digital.iter().copied().map(position),
            digital_tint,
            palette.dimensions.curve_line_width,
        );
        let digital_end = buffers.vertices.len();
        stroke(
            &mut buffers,
            self.points.iter().copied().map(position),
            palette.curve,
            palette.dimensions.curve_line_width,
        );
        let pending = tree
            .state
            .downcast_ref::<Option<Drag>>()
            .as_ref()
            .filter(|drag| drag.outside)
            .map(|drag| drag.id);
        let marker_radius = marker_size / 2.0;
        for &(id, marker) in &self.markers {
            let center = position(marker);
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle::new(
                        center - Vector::new(marker_radius, marker_radius),
                        Size::new(marker_size, marker_size),
                    ),
                    border: Border {
                        radius: palette.radius,
                        ..Border::default()
                    },
                    ..renderer::Quad::default()
                },
                if pending == Some(id) {
                    palette.danger
                } else {
                    palette.curve
                },
            );
        }
        if buffers.indices.is_empty() {
            return;
        }
        if matches!(renderer, Renderer::Secondary(_)) {
            let (digital, curve) = buffers.vertices.split_at(digital_end);
            let mut frame = geometry::Frame::with_bounds(renderer, bounds);
            for (vertices, tint) in [(digital, digital_tint), (curve, palette.curve)] {
                if !vertices.is_empty() {
                    frame.fill(&strip_outline(vertices), tint);
                }
            }
            renderer.draw_geometry(frame.into_geometry());
        } else {
            // 每一帧直接提交少量顶点，避开大尺寸动态图像的异步纹理上传。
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
    width: f32,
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
        let offset = offset * (width / 2.0);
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

#[cfg(test)]
#[path = "../../tests/src/fields/curve_test.rs"]
mod tests;
