//! 控件圆角的统一轮廓。直线与曲线相接时曲率为零，两个半角在对角线上光滑相接。

use std::f32::consts::FRAC_1_SQRT_2;

use iced::Background;
use iced::Color;
use iced::Gradient;
use iced::Rectangle;
use iced::Renderer;
use iced::Size;
use iced::Vector;
use iced::advanced::Renderer as _;
use iced::advanced::graphics::geometry;
use iced::advanced::graphics::geometry::Frame;
use iced::advanced::graphics::geometry::Path;
use iced::advanced::graphics::geometry::Renderer as _;
use iced::advanced::graphics::geometry::path::Builder;
use iced::advanced::renderer::Quad;
use iced::border::Radius;

// 保持原圆弧与 45° 角平分线的交点，圆角平滑程度不改变菜单内距。
const DIAGONAL: f32 = 1.0 - FRAC_1_SQRT_2;

pub(crate) fn corner_inset(radius: Radius, outline: f32) -> f32 {
    let radius = <[f32; 4]>::from(radius).into_iter().fold(0.0, f32::max);
    radius - (radius - outline).max(0.0) * FRAC_1_SQRT_2
}

pub(crate) fn fit_radius(bounds: Rectangle, radius: Radius) -> Radius {
    let limit = bounds.width.min(bounds.height) * 0.5;
    let fit = |r: f32| r.max(0.0).min(limit);
    Radius {
        top_left: fit(radius.top_left),
        top_right: fit(radius.top_right),
        bottom_right: fit(radius.bottom_right),
        bottom_left: fit(radius.bottom_left),
    }
}

fn contour(path: &mut Builder, bounds: Rectangle, radii: [f32; 4]) {
    let limit = bounds.width.min(bounds.height) * 0.5;
    if bounds.width == bounds.height && radii == [limit; 4] {
        path.circle(bounds.center(), limit);
        path.close();
        return;
    }
    let right = Vector::new(1.0, 0.0);
    let down = Vector::new(0.0, 1.0);
    let top_left = bounds.position();
    let top_right = top_left + right * bounds.width;
    let bottom_left = top_left + down * bounds.height;
    let bottom_right = bottom_left + right * bounds.width;

    let reach = |radius: f32| (1.5 * radius).min(limit);
    path.move_to(top_left + right * reach(radii[0]));
    for (corner, from, to, radius) in [
        (top_right, -right, down, radii[1]),
        (bottom_right, -down, -right, radii[2]),
        (bottom_left, right, -down, radii[3]),
        (top_left, down, right, radii[0]),
    ] {
        if radius == 0.0 {
            path.line_to(corner);
            continue;
        }
        let length = reach(radius);
        let d = DIAGONAL * radius;
        let handle = 3.0 * d + (length - radius) / 3.0;
        // 起点与前两个控制点共线，故与直边相接处曲率为零。
        // 对称控制点到中点的向量相同，镜像两段在中点的切线、曲率均相同。
        path.line_to(corner + from * length);
        path.bezier_curve_to(
            corner + from * handle,
            corner + from * (2.0 * d),
            corner + (from + to) * d,
        );
        path.bezier_curve_to(
            corner + to * (2.0 * d),
            corner + to * handle,
            corner + to * length,
        );
    }
    path.close();
}

#[derive(Default)]
pub(super) struct Corners {
    pending: Vec<(Quad, Background)>,
    batches: Vec<Batch>,
    next: usize,
    layers: Vec<usize>,
}

#[derive(Default)]
struct Batch {
    quads: Vec<(Quad, Background)>,
    cache: geometry::Cache<Renderer>,
}

impl Corners {
    pub(super) fn reset(&mut self) {
        self.pending.clear();
        self.batches.truncate(self.next);
        self.next = 0;
        self.layers.clear();
    }

    pub(super) fn start_layer(&mut self) {
        self.layers.push(self.next);
    }

    pub(super) fn end_layer(&mut self) {
        self.layers.pop();
    }

    pub(super) fn fill(&mut self, renderer: &mut Renderer, mut quad: Quad, background: Background) {
        // Iced 同层先画原生矩形再画几何图形。面板之后的分隔线和光标须与面板按序绘制。
        if quad.border.radius == Radius::default()
            && self.pending.is_empty()
            && self.next == self.layers.last().copied().unwrap_or_default()
        {
            renderer.fill_quad(quad, background);
            return;
        }
        if quad.shadow.color.a > 0.0 {
            renderer.fill_quad(
                Quad {
                    border: iced::Border::default().rounded(quad.border.radius),
                    ..quad
                },
                Color::TRANSPARENT,
            );
        }
        if matches!(background, Background::Color(color) if color.a == 0.0)
            && (quad.border.width <= 0.0 || quad.border.color.a == 0.0)
        {
            return;
        }
        if quad.snap {
            let bounds = &mut quad.bounds;
            let x = bounds.x.round();
            let y = bounds.y.round();
            bounds.width = (bounds.x + bounds.width).round() - x;
            bounds.height = (bounds.y + bounds.height).round() - y;
            bounds.x = x;
            bounds.y = y;
        }
        if quad.bounds.width > 0.0 && quad.bounds.height > 0.0 {
            self.pending.push((quad, background));
        }
    }

    pub(super) fn flush(&mut self, renderer: &mut Renderer, viewport: Size) {
        let Some(bounds) = self
            .pending
            .iter()
            .map(|(quad, _)| quad.bounds)
            .reduce(|a, b| a.union(&b))
        else {
            return;
        };
        // 复用上一帧同位置的批次，静止面板不重复细分，也不会触发软件后端整片重绘。
        if self.next == self.batches.len() {
            self.batches.push(Batch::default());
        }
        let batch = &mut self.batches[self.next];
        self.next += 1;
        if batch.quads != self.pending {
            batch.cache.clear();
            std::mem::swap(&mut batch.quads, &mut self.pending);
        }
        self.pending.clear();
        let geometry = batch.cache.draw_with_bounds(renderer, bounds, |frame| {
            for &(quad, background) in &batch.quads {
                draw(frame, quad, background);
            }
        });
        type Geometry = <Renderer as geometry::Renderer>::Geometry;
        if let Geometry::Primary(iced_wgpu::Geometry::Cached(cache)) = &geometry
            && let Some(meshes) = &cache.meshes
        {
            super::mesh_cache::draw(renderer, meshes.clone(), viewport);
        } else {
            renderer.draw_geometry(geometry);
        }
    }
}

fn draw(frame: &mut Frame<Renderer>, quad: Quad, background: Background) {
    let bounds = quad.bounds;
    let border = quad.border;
    let radii = <[f32; 4]>::from(fit_radius(bounds, border.radius));
    let width = border.width.max(0.0);
    let inner = bounds.shrink(width);
    let has_inner = inner.width > 0.0 && inner.height > 0.0;
    let inner_radii = radii.map(|r| (r - width).max(0.0));

    if width > 0.0 && border.color.a > 0.0 {
        let outline = Path::new(|path| {
            contour(path, bounds, radii);
            // 实色填充覆盖边框内缘，避免两次抗锯齿之间露出底色。透明填充需镂空。
            if has_inner && !matches!(background, Background::Color(color) if color.a == 1.0) {
                contour(path, inner, inner_radii);
            }
        });
        frame.fill(
            &outline,
            geometry::Fill {
                style: geometry::Style::Solid(border.color),
                rule: geometry::fill::Rule::EvenOdd,
            },
        );
    }
    if !has_inner {
        return;
    }
    let fill = match background {
        Background::Color(color) if color.a == 0.0 => return,
        Background::Color(color) => geometry::Fill::from(color),
        Background::Gradient(Gradient::Linear(gradient)) => {
            let (start, end) = gradient.angle.to_distance(&bounds);
            geometry::gradient::Linear {
                start,
                end,
                stops: gradient.stops,
            }
            .into()
        }
    };
    if inner_radii == [0.0; 4] {
        frame.fill_rectangle(inner.position(), inner.size(), fill);
    } else {
        frame.fill(&Path::new(|path| contour(path, inner, inner_radii)), fill);
    }
}

#[cfg(test)]
#[path = "../../tests/src/render/corners_test.rs"]
mod tests;
