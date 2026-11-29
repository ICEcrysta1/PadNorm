//! 内置型号布局决定控件身份与位置；SVG 轮廓负责高亮和命中，引线在布局后计算。

use crate::i18n::message;
use std::collections::VecDeque;
use std::fmt;
use std::io;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;

use iced::Color;
use iced::Element;
use iced::Fill;
use iced::Length;
use iced::Point;
use iced::Rectangle;
use iced::Renderer;
use iced::Size;
use iced::Task;
use iced::Theme;
use iced::Transformation;
use iced::Vector;
use iced::advanced::Layout as WidgetLayout;
use iced::advanced::Renderer as _;
use iced::advanced::Widget;
use iced::advanced::graphics::color;
use iced::advanced::graphics::mesh;
use iced::advanced::graphics::mesh::Renderer as _;
use iced::advanced::layout;
use iced::advanced::renderer;
use iced::advanced::widget::Tree;
use iced::mouse;
use iced::widget::Space;
use iced::widget::Stack;
use iced::widget::container;
use iced::widget::pin;
use iced::widget::responsive;
use iced::widget::sensor;
use serde::Deserialize;

use crate::mapping::GamepadButton;
use crate::mapping::gamepad::device::models::DeviceDefinition;
use crate::settings::profile::Layer;
use crate::ui::controls;
use crate::ui::theme::Palette;
use crate::ui::theme::{self};
use controls::gamepad_art::GamepadArt;
use controls::leader;
use controls::leader::Obstacle;
use controls::leader::Side;
use controls::svg_geometry::ControllerImage;
use controls::svg_geometry::DpadSector;
use controls::svg_geometry::HorizontalHalf;
use controls::svg_geometry::SvgGeometry;
use controls::svg_geometry::SvgShape;

use super::Message;
use super::selection::Selection;
use super::selection::target_icon;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Definition {
    canvas: Canvas,
    controls: Vec<Control>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Canvas {
    width: f32,
    height: f32,
    image_top: f32,
    image_side_space: f32,
    button_size: [f32; 2],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Control {
    control: String,
    anchor: Option<[f32; 2]>,
    hit_size: Option<[f32; 2]>,
    shape_ids: Vec<String>,
    half: Option<HorizontalHalf>,
    sector: Option<DpadSector>,
    #[serde(default = "enabled")]
    interactive: bool,
    position: Position,
}

fn enabled() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Position {
    side: Edge,
    x: f32,
    y: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

impl From<Edge> for Side {
    fn from(edge: Edge) -> Self {
        match edge {
            Edge::Left => Self::Left,
            Edge::Right => Self::Right,
            Edge::Top => Self::Top,
            Edge::Bottom => Self::Bottom,
        }
    }
}

struct Builtin {
    device: &'static DeviceDefinition,
    selections: Vec<Selection>,
    definition: Definition,
    geometry: SvgGeometry,
    shapes: Vec<Option<Arc<SvgShape>>>,
    reference: OnceLock<Layout>,
    layouts: Mutex<VecDeque<Arc<Layout>>>,
}

impl Builtin {
    fn load(device: &'static DeviceDefinition) -> io::Result<Self> {
        let art = GamepadArt::for_model(device.id)
            .ok_or_else(|| io::Error::other(message::err_ui_layout_incomplete()))?;
        let definition: Definition =
            serde_saphyr::from_str(art.layout).map_err(io::Error::other)?;
        let geometry = SvgGeometry::from_svg(art.svg)?;
        let expected: Vec<_> = Selection::for_device(device).collect();
        let mut controls = Vec::new();
        for control in &definition.controls {
            let selection = Selection::parse(&control.control)?;
            if controls.contains(&selection) {
                return Err(io::Error::other(message::err_ui_layout_duplicate()));
            }
            if !expected.contains(&selection) {
                return Err(io::Error::other(message::err_ui_layout_unsupported()));
            }
            if control.interactive && control.shape_ids.is_empty() {
                return Err(io::Error::other(message::err_ui_layout_outline()));
            }
            if control.half.is_none() && (control.anchor.is_none() || control.hit_size.is_none()) {
                return Err(io::Error::other(message::err_ui_layout_anchor()));
            }
            controls.push(selection);
        }
        if controls.len() != expected.len()
            || expected.iter().any(|control| !controls.contains(control))
        {
            return Err(io::Error::other(message::err_ui_layout_incomplete()));
        }
        let shapes = definition
            .controls
            .iter()
            .map(|control| geometry.shape(&control.shape_ids, control.half, control.sector))
            .collect::<io::Result<_>>()?;
        Ok(Self {
            device,
            selections: controls,
            definition,
            geometry,
            shapes,
            reference: OnceLock::new(),
            layouts: Mutex::default(),
        })
    }

    fn routed_layout(&self, size: Size) -> Arc<Layout> {
        let mut layouts = self.layouts.lock().unwrap();
        let layout = layouts
            .iter()
            .position(|layout| layout.size == size)
            .and_then(|index| layouts.remove(index))
            .unwrap_or_else(|| {
                let reference = self.reference.get_or_init(|| route_layout(self));
                Arc::new(reference.project(size))
            });
        layouts.push_front(layout.clone());
        layouts.truncate(4);
        layout
    }
}

#[derive(Clone)]
struct Target {
    selection: Selection,
    anchor: Point,
    source: Obstacle,
    button: Rectangle,
    side: Side,
    shape: Option<Arc<SvgShape>>,
    interactive: bool,
}

impl Target {
    fn link_end(&self) -> Point {
        let button = self.button;
        match self.side {
            Side::Left => Point::new(button.x + button.width, button.center_y()),
            Side::Right => Point::new(button.x, button.center_y()),
            Side::Top => Point::new(button.center_x(), button.y + button.height),
            Side::Bottom => Point::new(button.center_x(), button.y),
        }
    }
}

/// 引线、纹理和光晕共用一次后台准备。快速变化只保留最后一个尚未开始的请求。
#[derive(Clone)]
pub(super) struct Diagram {
    device: &'static DeviceDefinition,
    frame: Option<Arc<Prepared>>,
    requested: Option<Request>,
    prepare: crate::ui::Operation<Request>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::ui) struct Request {
    size: Size,
    selection: Selection,
    theme: theme::Palette,
}

impl Request {
    fn for_view(size: Size, selection: Selection, theme: theme::Palette) -> Self {
        Self {
            size,
            selection,
            theme,
        }
    }

    fn same_appearance(self, other: Self) -> bool {
        self.selection == other.selection && self.theme == other.theme
    }

    fn layout_size(self, canvas: &Canvas) -> Size {
        // 高度限制手柄缩放时，多出的横向留白只在绘制时用于居中。
        let fitted_width = (self.size.height / canvas.height) * canvas.width;
        Size::new(self.size.width.min(fitted_width), self.size.height)
    }
}

pub(in crate::ui) struct Prepared {
    request: Request,
    builtin: Arc<Builtin>,
    layout: Arc<Layout>,
    controller: ControllerImage,
    links: mesh::Cache,
    presentation: Mutex<Option<(Arc<Layout>, mesh::Cache)>>,
}

impl fmt::Debug for Prepared {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("Prepared")
            .field(&self.request)
            .finish()
    }
}

impl Prepared {
    fn matches(&self, request: Request) -> bool {
        self.request.same_appearance(request)
            && self.layout.size == request.layout_size(&self.builtin.definition.canvas)
    }

    fn build(
        device: &'static DeviceDefinition,
        request: Request,
        previous: Option<Arc<Self>>,
    ) -> io::Result<Arc<Self>> {
        let builtin = match &previous {
            Some(previous) => previous.builtin.clone(),
            None => Arc::new(Builtin::load(device)?),
        };
        let size = request.layout_size(&builtin.definition.canvas);
        let layout = builtin.routed_layout(size);
        let selected_shape = layout
            .targets
            .iter()
            .find(|target| target.selection == request.selection)
            .and_then(|target| target.shape.as_ref());
        const TEXTURE_STEP: f32 = 32.0;
        let width = ((layout.image.width / TEXTURE_STEP).round() * TEXTURE_STEP).max(TEXTURE_STEP);
        let palette = request.theme;
        let controller = builtin.geometry.prepare(palette, width, selected_shape);
        let colors = [palette.blue, palette.mapping_line];
        let links = previous
            .as_ref()
            .filter(|frame| {
                Arc::ptr_eq(&frame.layout, &layout)
                    && frame.request.selection == request.selection
                    && [frame.request.theme.blue, frame.request.theme.mapping_line] == colors
            })
            .map_or_else(
                || link_mesh(&layout, request.selection, colors),
                |frame| frame.links.clone(),
            );
        Ok(Arc::new(Self {
            request,
            builtin,
            layout,
            controller,
            links,
            presentation: Mutex::default(),
        }))
    }

    fn presentation(&self, viewport: Size) -> (Arc<Layout>, mesh::Cache) {
        let request = Request::for_view(viewport, self.request.selection, self.request.theme);
        let size = request.layout_size(&self.builtin.definition.canvas);
        if self.layout.size == size || size.width <= 0.0 || size.height <= 0.0 {
            return (self.layout.clone(), self.links.clone());
        }
        let mut presentation = self.presentation.lock().unwrap();
        if let Some((layout, links)) = presentation
            .as_ref()
            .filter(|(layout, _)| layout.size == size)
        {
            return (layout.clone(), links.clone());
        }

        let layout = self.builtin.routed_layout(size);
        let palette = request.theme;
        let links = link_mesh(
            &layout,
            request.selection,
            [palette.blue, palette.mapping_line],
        );
        *presentation = Some((layout.clone(), links.clone()));
        (layout, links)
    }
}

struct Layout {
    size: Size,
    image: Rectangle,
    targets: Vec<Target>,
    routes: Vec<Vec<Point>>,
}

impl Layout {
    fn project(&self, size: Size) -> Self {
        let fit = (size.width / self.size.width).min(size.height / self.size.height);
        let mut previous = [None, None];
        let mut first = f32::INFINITY;
        let mut last = f32::NEG_INFINITY;
        let mut row_scale = 0.0_f32;
        for target in &self.targets {
            let column = match target.side {
                Side::Left => 0,
                Side::Right => 1,
                _ => continue,
            };
            let center = target.button.center_y();
            first = first.min(center);
            last = last.max(center);
            if let Some(previous) = previous[column].replace(center) {
                row_scale = row_scale.max(target.button.height / (center - previous).abs());
            }
        }
        // 紧凑画布先收缩外围留白，给固定大小的按钮留出原有的列间距。
        let button = self.targets[0].button.size();
        let max_rows = (size.height - button.height) / (last - first);
        let max_width = (size.width - 2.0 * button.width) / self.image.width;
        let scale = fit.max(row_scale.min(max_rows).min(max_width));
        let min_y = button.height / 2.0 - first * scale;
        let max_y = size.height - button.height / 2.0 - last * scale;
        let offset = Point::new(
            (size.width - self.size.width * scale) / 2.0,
            ((size.height - self.size.height * scale) / 2.0)
                .max(min_y)
                .min(max_y),
        );
        let point = |point: Point| offset + Vector::new(point.x * scale, point.y * scale);
        let rect = |rect: Rectangle| {
            Rectangle::new(
                point(rect.position()),
                Size::new(rect.width * scale, rect.height * scale),
            )
        };
        let extra = scale - 1.0;
        let mut targets = self.targets.clone();
        let mut routes = Vec::with_capacity(targets.len());
        for (target, route) in targets.iter_mut().zip(&self.routes) {
            let reference_end = target.link_end();
            let Size { width, height } = target.button.size();
            // 按钮固定尺寸，放大时沿原线尾向外延伸，保持画布边距。
            let (outward, button_offset) = match target.side {
                Side::Left => (
                    Vector::new(-reference_end.x, 0.0),
                    Vector::new(-width, -height / 2.0),
                ),
                Side::Right => (
                    Vector::new(self.size.width - reference_end.x, 0.0),
                    Vector::new(0.0, -height / 2.0),
                ),
                Side::Top => (
                    Vector::new(0.0, -reference_end.y),
                    Vector::new(-width / 2.0, -height),
                ),
                Side::Bottom => (
                    Vector::new(0.0, self.size.height - reference_end.y),
                    Vector::new(-width / 2.0, 0.0),
                ),
            };
            let mut position = point(reference_end) + outward * extra + button_offset;
            match target.side {
                Side::Left | Side::Right => {
                    position.x = position.x.clamp(0.0, (size.width - width).max(0.0));
                }
                Side::Top | Side::Bottom => {
                    position.y = position.y.clamp(0.0, (size.height - height).max(0.0));
                }
            }
            target.button = Rectangle::new(position, target.button.size());
            target.anchor = point(target.anchor);
            target.source = match target.source {
                Obstacle::Rectangle(bounds) => Obstacle::Rectangle(rect(bounds)),
                Obstacle::Circle { center, radius } => Obstacle::Circle {
                    center: point(center),
                    radius: radius * scale,
                },
            };
            let mut route = if scale > 0.0 {
                route.iter().copied().map(point).collect::<Vec<_>>()
            } else {
                Vec::new()
            };
            if let Some(last) = route.last_mut() {
                *last = target.link_end();
            }
            routes.push(route);
        }
        Self {
            size,
            image: rect(self.image),
            targets,
            routes,
        }
    }
}

impl Diagram {
    pub(super) fn new(device: &'static DeviceDefinition) -> Self {
        Self {
            device,
            frame: None,
            requested: None,
            prepare: crate::ui::Operation::default(),
        }
    }

    pub(super) fn request(&mut self, request: Request) -> Task<Message> {
        if request.size.width < 8.0 || request.size.height < 8.0 {
            return Task::none();
        }
        self.requested = Some(request);
        self.start(None)
    }

    pub(super) fn ready(&mut self, result: Result<Arc<Prepared>, String>) -> Task<Message> {
        let completed = self.prepare.active().copied();
        self.prepare.finish();
        let prepared = match result {
            Ok(frame) => {
                // 持续缩放时提交已完成的尺寸。选区或配色变化仍须等对应帧。
                if self.requested.is_some_and(|request| {
                    frame.request.same_appearance(request)
                        && self
                            .frame
                            .as_ref()
                            .is_none_or(|visible| !visible.matches(request))
                }) {
                    self.frame = Some(frame.clone());
                }
                Some(frame)
            }
            Err(error) => {
                crate::messages::error(crate::messages::Category::Mapping, error);
                None
            }
        };
        if self.requested == completed {
            self.requested = None;
        }
        self.start(prepared)
    }

    fn start(&mut self, prepared: Option<Arc<Prepared>>) -> Task<Message> {
        let Some(request) = self.requested else {
            return Task::none();
        };
        if self
            .frame
            .as_ref()
            .is_some_and(|frame| frame.matches(request))
        {
            return Task::none();
        }
        self.prepare.run(request, || {
            let device = self.device;
            let previous = prepared.or_else(|| self.frame.clone());
            crate::ui::background_task(
                crate::settings::file::Background::Detached,
                move |_| Prepared::build(device, request, previous),
                Message::DiagramReady,
            )
        })
    }

    pub(super) fn view<'a>(
        &'a self,
        palette: Palette,
        selected: Selection,
        draft: &'a Layer,
        changed: &'a std::collections::BTreeSet<Selection>,
        capabilities: crate::mapping::gamepad::device::models::InputCapabilities,
        icons: &'a crate::ui::pages::plugin::ButtonIcons,
    ) -> Element<'a, Message> {
        let theme = palette;
        let request = move |size| {
            Message::DiagramRequested(Box::new(Request::for_view(size, selected, theme)))
        };
        sensor(
            responsive(move |size| {
                let Some(frame) = &self.frame else {
                    return Space::new().width(Fill).height(Fill).into();
                };
                if size.width <= 0.0 || size.height <= 0.0 {
                    return Space::new().width(Fill).height(Fill).into();
                }
                let (presented, links) = frame.presentation(size);
                let Layout { image, targets, .. } = presented.as_ref();
                let offset = Vector::new(
                    (size.width - presented.size.width) / 2.0,
                    (size.height - presented.size.height) / 2.0,
                );
                let image_position = image.position() + offset;
                let padding = ControllerImage::padding(image.width);
                let mut content: Vec<Element<'a, Message>> = vec![
                    pin(frame.controller.view(image.size()))
                        .position(image_position - Vector::new(padding, padding))
                        .into(),
                    pin(Element::new(Links {
                        size: presented.size,
                        mesh: links,
                    }))
                    .position(Point::ORIGIN + offset)
                    .into(),
                ];
                // 同心轮廓的大区域先入栈，小区域优先命中，外圈仍可选择按压项。
                let mut hits: Vec<_> = targets
                    .iter()
                    .filter(|target| {
                        target.interactive && target.selection.is_supported(capabilities)
                    })
                    .filter_map(|target| target.shape.as_ref().map(|shape| (target, shape)))
                    .collect();
                hits.sort_by(|(_, a), (_, b)| {
                    let a = a.bounds();
                    let b = b.bounds();
                    (b.width * b.height).total_cmp(&(a.width * a.height))
                });
                for (target, shape) in hits {
                    let hit = shape.hit_area(
                        frame.builtin.geometry.bounds,
                        image.size(),
                        Some(Message::Select(target.selection)),
                    );
                    content.push(pin(hit).position(image_position).into());
                }
                for target in targets {
                    let icon = match target.selection {
                        Selection::Button(source) => target_icon(
                            palette,
                            &draft.binding(source).unwrap().target,
                            frame.builtin.device,
                            icons,
                        ),
                        _ => target.selection.icon(palette, frame.builtin.device).into(),
                    };
                    let control = controls::mapping_button(
                        palette,
                        icon,
                        selected == target.selection,
                        changed.contains(&target.selection),
                        target
                            .selection
                            .is_supported(capabilities)
                            .then_some(Message::Select(target.selection)),
                    );
                    content.push(
                        pin(control)
                            .position(target.button.position() + offset)
                            .into(),
                    );
                }
                container(
                    Stack::with_children(content)
                        .width(size.width)
                        .height(size.height),
                )
                .clip(true)
                .into()
            })
            .height(Fill),
        )
        .key((self.device.id, selected, theme.revision()))
        .on_show(request)
        .on_resize(request)
        .into()
    }
}

const HIGHLIGHTED_LEADER_HALF_WIDTH: f32 = 1.0;

fn route_layout(builtin: &Builtin) -> Layout {
    // 设计画布决定出线方向，紧凑布局只改变最终投影。
    let canvas = &builtin.definition.canvas;
    let size = Size::new(canvas.width, canvas.height);
    let (image, targets) = reference_geometry(builtin);
    let Size { width, height } = size;
    let face_bounds = targets
        .iter()
        .filter(|target| target.selection.is_face_button())
        .map(|target| target.source.bounds())
        .reduce(|bounds, other| bounds.union(&other));
    let mut routes: Vec<Vec<Point>> = Vec::with_capacity(targets.len());
    for target in &targets {
        let face_button = target.selection.is_face_button();
        let end = target.link_end();
        let mut obstacles: Vec<_> = targets
            .iter()
            .flat_map(|other| {
                let same_source = other.anchor.distance(target.anchor) < 0.1;
                let mut source = other.source;
                // 相邻主键需要避开高亮引线的整个线宽，不能只按中心线相切。
                if face_button
                    && other.selection.is_face_button()
                    && let Obstacle::Circle { radius, .. } = &mut source
                {
                    *radius += HIGHLIGHTED_LEADER_HALF_WIDTH;
                }
                [
                    (!same_source && (face_button || !other.selection.is_face_button()))
                        .then_some(source),
                    (other.selection != target.selection)
                        .then_some(Obstacle::Rectangle(other.button)),
                ]
                .into_iter()
                .flatten()
            })
            .collect();
        // 给四主键外框保留少量间隙，避免缩放时贴边的线路因坐标舍入进入区域。
        if !face_button && let Some(bounds) = face_bounds {
            obstacles.push(Obstacle::Rectangle(bounds.expand(0.25)));
        }
        obstacles.extend(
            [
                Rectangle::new(
                    Point::new(-10_000.0, -10_000.0),
                    Size::new(width + 20_000.0, 10_000.0),
                ),
                Rectangle::new(
                    Point::new(-10_000.0, height),
                    Size::new(width + 20_000.0, 10_000.0),
                ),
                Rectangle::new(Point::new(-10_000.0, 0.0), Size::new(10_000.0, height)),
                Rectangle::new(Point::new(width, 0.0), Size::new(10_000.0, height)),
            ]
            .map(Obstacle::Rectangle),
        );
        // 共享起点的控件（例如轴与按压）允许从同一点出发。
        let occupied: Vec<_> = routes
            .iter()
            .filter(|route| {
                route
                    .first()
                    .is_some_and(|point| point.distance(target.anchor) > 0.1)
            })
            .cloned()
            .collect();
        routes.push(leader::route(
            target.anchor,
            end,
            target.side,
            &obstacles,
            &occupied,
        ));
    }
    // 路由全部完成后统一裁剪，保留避障计算所需的原始共享起点；尺寸不变时直接复用。
    for (target, route) in targets.iter().zip(&mut routes) {
        if let Some(shape) = target.shape.as_deref() {
            clip_source(route, shape, image, builtin.geometry.bounds);
        }
    }
    Layout {
        size,
        image,
        targets,
        routes,
    }
}

/// 引线直接绘制少量三角形；尺寸或选择变化时更新，状态刷新复用 GPU 缓存。
fn link_mesh(layout: &Layout, selected: Selection, [accent, line]: [Color; 2]) -> mesh::Cache {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let routes = layout.targets.iter().zip(&layout.routes);
    let highlighted = routes
        .clone()
        .filter(|(target, _)| target.selection == selected);
    let normal = routes.filter(|(target, _)| target.selection != selected);
    // 选中引线最后绘制，重叠段也保留高亮色。
    for (target, route) in normal.chain(highlighted) {
        if route.len() < 2 {
            continue;
        }
        let active = target.selection == selected;
        let tint = if active { accent } else { line };
        let half_width = if active {
            HIGHLIGHTED_LEADER_HALF_WIDTH
        } else {
            0.5
        };
        let base = vertices.len() as u32;
        let normal = |a: Point, b: Point| {
            let delta = b - a;
            Vector::new(-delta.y, delta.x) / delta.x.hypot(delta.y)
        };
        for (index, &point) in route.iter().enumerate() {
            let offset = if index == 0 {
                normal(point, route[1])
            } else if index + 1 == route.len() {
                normal(route[index - 1], point)
            } else {
                let a = normal(route[index - 1], point);
                let b = normal(point, route[index + 1]);
                (a + b) / (1.0 + a.x * b.x + a.y * b.y)
            };
            // 实际线宽由网格定义，边缘覆盖率交给窗口的 MSAA。
            for distance in [half_width, -half_width] {
                let position = point + offset * distance;
                vertices.push(mesh::SolidVertex2D {
                    position: [position.x, position.y],
                    color: color::pack(tint),
                });
            }
            if index > 0 {
                let next = base + index as u32 * 2;
                indices.extend([next - 2, next - 1, next, next, next - 1, next + 1]);
            }
        }
    }
    // 无可行引线时不生成空网格，GPU 上传要求顶点和索引缓冲非空。
    if indices.is_empty() {
        return mesh::Cache::new(Arc::from([]));
    }
    mesh::Cache::new(Arc::from([mesh::Mesh::Solid {
        buffers: mesh::Indexed { vertices, indices },
        transformation: Transformation::IDENTITY,
        clip_bounds: Rectangle::with_size(layout.size),
    }]))
}

/// 从外部沿引线回溯，裁到对应按钮的真实边缘；复用填充蒙版，无须重新解析SVG。
fn clip_source(route: &mut Vec<Point>, shape: &SvgShape, image: Rectangle, viewport: Rectangle) {
    let scale = image.width / viewport.width;
    let to_svg = |point: Point| viewport.position() + (point - image.position()) / scale;
    for (index, pair) in route.windows(2).enumerate().rev() {
        let start = to_svg(pair[0]);
        let end = to_svg(pair[1]);
        if !Obstacle::Rectangle(shape.bounds()).hits(start, end) {
            continue;
        }
        // 步长为填充蒙版半个像素，覆盖凹边、孔洞和分区；仅在画布尺寸变化时执行。
        let steps = (start.distance(end) * 4.0).ceil() as usize;
        let mut outside = pair[1];
        for step in 1..=steps {
            let point = pair[1] + (pair[0] - pair[1]) * (step as f32 / steps as f32);
            if shape.contains_fill(to_svg(point)) {
                let mut inside = point;
                for _ in 0..8 {
                    let middle = outside + (inside - outside) * 0.5;
                    if shape.contains_fill(to_svg(middle)) {
                        inside = middle;
                    } else {
                        outside = middle;
                    }
                }
                route.drain(..index);
                route[0] = outside;
                return;
            }
            outside = point;
        }
    }
}

struct Links {
    size: Size,
    mesh: mesh::Cache,
}

impl Widget<Message, Theme, Renderer> for Links {
    fn size(&self) -> Size<Length> {
        Size::new(self.size.width.into(), self.size.height.into())
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, _: &layout::Limits) -> layout::Node {
        layout::Node::new(self.size)
    }

    fn draw(
        &self,
        _: &Tree,
        renderer: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: WidgetLayout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
        renderer.with_translation(layout.position() - Point::ORIGIN, |renderer| {
            renderer.draw_mesh_cache(self.mesh.clone());
        });
    }
}

fn reference_geometry(builtin: &Builtin) -> (Rectangle, Vec<Target>) {
    let canvas = &builtin.definition.canvas;
    let image_width = canvas.width - canvas.image_side_space;
    let shape = &builtin.geometry;
    let Rectangle {
        x: vx,
        y: vy,
        width: vw,
        height: vh,
    } = shape.bounds;
    let scale = image_width / vw;
    let image = Rectangle::new(
        Point::new((canvas.width - image_width) / 2.0, canvas.image_top),
        Size::new(image_width, vh * scale),
    );
    let transform =
        |[x, y]: [f32; 2]| Point::new(image.x + (x - vx) * scale, image.y + (y - vy) * scale);
    let targets = builtin
        .definition
        .controls
        .iter()
        .zip(&builtin.shapes)
        .zip(&builtin.selections)
        .map(|((control, shape), &selection)| {
            let (anchor, [source_width, source_height]) =
                source_geometry(control, shape.as_deref());
            let anchor = transform(anchor);
            let padding = 1.5 * scale + 0.5;
            let source_bounds = Rectangle::new(
                Point::new(
                    anchor.x - source_width * scale / 2.0 - padding,
                    anchor.y - source_height * scale / 2.0 - padding,
                ),
                Size::new(
                    source_width * scale + 2.0 * padding,
                    source_height * scale + 2.0 * padding,
                ),
            );
            let source = if selection.is_face_button()
                || matches!(
                    selection,
                    Selection::LeftStick
                        | Selection::RightStick
                        | Selection::Button(GamepadButton::LeftStick | GamepadButton::RightStick)
                ) {
                Obstacle::Circle {
                    center: anchor,
                    radius: source_width.max(source_height) * scale / 2.0 + padding,
                }
            } else {
                Obstacle::Rectangle(source_bounds)
            };
            let x = match control.position.side {
                Edge::Left => control.position.x,
                Edge::Right => canvas.width - control.position.x - canvas.button_size[0],
                Edge::Top | Edge::Bottom => canvas.width / 2.0 + control.position.x,
            };
            Target {
                selection,
                anchor,
                source,
                button: Rectangle::new(
                    Point::new(x, control.position.y),
                    Size::new(canvas.button_size[0], canvas.button_size[1]),
                ),
                side: control.position.side.into(),
                shape: shape.clone(),
                interactive: control.interactive,
            }
        })
        .collect();
    (image, targets)
}

fn source_geometry(control: &Control, shape: Option<&SvgShape>) -> ([f32; 2], [f32; 2]) {
    if control.half.is_some() {
        let bounds = shape.expect("SVG 分区必须有实际轮廓").bounds();
        (
            [bounds.center_x(), bounds.center_y()],
            [bounds.width, bounds.height],
        )
    } else {
        (
            control.anchor.expect("普通控件必须有连接点"),
            control.hit_size.expect("普通控件必须有命中范围"),
        )
    }
}

#[cfg(test)]
#[path = "../../../../tests/src/ui/pages/button_mapping/diagram_test.rs"]
mod tests;
