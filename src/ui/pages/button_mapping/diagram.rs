//! 内置型号布局决定控件身份与位置；SVG 轮廓负责高亮和命中，引线在布局后计算。

use std::{cell::RefCell, io, sync::Arc};

use iced::advanced::{
    Layout as WidgetLayout, Widget,
    graphics::{color, mesh},
    layout, renderer,
    widget::Tree,
};
use iced::advanced::{Renderer as _, graphics::mesh::Renderer as _};
use iced::widget::{Stack, pin, responsive};
use iced::{
    Element, Fill, Length, Point, Rectangle, Renderer, Size, Theme, Transformation, Vector, mouse,
};
use serde::Deserialize;

use crate::devices::gamepad::DeviceDefinition;
use crate::mapping::{
    GamepadButton, Layer,
    dualsense::{Button as DualSenseButton, TouchpadSide},
    xbox::Button as XboxButton,
};
use crate::ui::{controls, theme};
use controls::leader::{self, Obstacle, Side};
use controls::svg_geometry::{DpadSector, HorizontalHalf, IMAGE_PADDING, SvgGeometry, SvgShape};

use super::{
    Message, changed,
    selection::{Selection, target_icon},
};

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
}

impl Builtin {
    fn load(device: &'static DeviceDefinition) -> io::Result<Self> {
        let definition: Definition =
            serde_saphyr::from_str(device.layout_yaml).map_err(io::Error::other)?;
        let geometry = SvgGeometry::from_svg(device.svg)?;
        let expected: Vec<_> = device
            .buttons
            .iter()
            .copied()
            .filter(|button| *button != GamepadButton::DualSense(DualSenseButton::TouchpadClick))
            .map(Selection::Button)
            .chain([Selection::LeftStick, Selection::RightStick])
            .chain(
                (!device.is_xbox())
                    .then_some([
                        Selection::Touchpad(TouchpadSide::Left),
                        Selection::Touchpad(TouchpadSide::Right),
                    ])
                    .into_iter()
                    .flatten(),
            )
            .collect();
        let mut controls = Vec::new();
        for control in &definition.controls {
            let selection = Selection::parse(&control.control, device)?;
            if controls.contains(&selection) {
                return Err(io::Error::other(i18n!(err_ui_layout_duplicate)));
            }
            if !expected.contains(&selection) {
                return Err(io::Error::other(i18n!(err_ui_layout_unsupported)));
            }
            if control.interactive && control.shape_ids.is_empty() {
                return Err(io::Error::other(i18n!(err_ui_layout_outline)));
            }
            if control.half.is_none() && (control.anchor.is_none() || control.hit_size.is_none()) {
                return Err(io::Error::other(i18n!(err_ui_layout_anchor)));
            }
            controls.push(selection);
        }
        if controls.len() != expected.len()
            || expected.iter().any(|control| !controls.contains(control))
        {
            return Err(io::Error::other(i18n!(err_ui_layout_incomplete)));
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
        })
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

#[derive(Clone)]
pub(super) struct Diagram {
    builtin: Arc<Builtin>,
    layout: RefCell<Option<Layout>>,
}

#[derive(Clone)]
struct Layout {
    size: Size,
    image: Rectangle,
    targets: Vec<Target>,
    routes: Vec<Vec<Point>>,
    links: Option<(Selection, u64, mesh::Cache)>,
}

impl Diagram {
    pub(super) fn new(device: &'static DeviceDefinition) -> Self {
        Self {
            builtin: Arc::new(Builtin::load(device).expect("编译内置的型号布局与 SVG 必须有效")),
            layout: RefCell::new(None),
        }
    }

    pub(super) fn view<'a>(
        &'a self,
        selected: Selection,
        draft: &'a Layer,
        saved: &'a Layer,
    ) -> Element<'a, Message> {
        responsive(move |size| {
            // 参考画布只定义比例；真实尺寸由页面扣除标题、配置栏和图例后决定。
            let Size { width, height } = size;
            let mut cached = self.layout.borrow_mut();
            if cached.as_ref().is_none_or(|layout| layout.size != size) {
                *cached = Some(route_layout(size, &self.builtin));
            }
            let layout = cached.as_mut().unwrap();
            if layout
                .links
                .as_ref()
                .is_none_or(|(selection, revision, _)| {
                    *selection != selected || *revision != theme::revision()
                })
            {
                layout.links = Some((selected, theme::revision(), link_mesh(layout, selected)));
            }
            let Layout {
                image,
                targets,
                links,
                ..
            } = layout;
            let mut content: Vec<Element<'a, Message>> = Vec::new();
            let selected_shape = targets
                .iter()
                .find(|target| target.selection == selected)
                .and_then(|target| target.shape.as_ref());
            content.push(
                pin(self.builtin.geometry.view(image.size(), selected_shape))
                    .position(image.position() - Vector::new(IMAGE_PADDING, IMAGE_PADDING))
                    .into(),
            );
            // 引线覆盖手柄底图和光晕，避免穿过轮廓时被遮挡。
            content.push(Element::new(Links {
                size,
                mesh: links.as_ref().unwrap().2.clone(),
            }));
            // 同心轮廓的大区域先入栈，小区域优先命中，外圈仍可选择按压项。
            let mut hits: Vec<_> = targets
                .iter()
                .filter(|target| target.interactive)
                .filter_map(|target| target.shape.as_ref().map(|shape| (target, shape)))
                .collect();
            hits.sort_by(|(_, a), (_, b)| {
                let a = a.bounds();
                let b = b.bounds();
                (b.width * b.height).total_cmp(&(a.width * a.height))
            });
            for (target, shape) in hits {
                let hit = shape.hit_area(
                    self.builtin.geometry.bounds,
                    image.size(),
                    Message::Select(target.selection),
                );
                content.push(pin(hit).position(image.position()).into());
            }
            for target in targets {
                let icon = match target.selection {
                    Selection::Button(source) => target_icon(draft.binding(source).unwrap().target),
                    _ => target.selection.icon(self.builtin.device).into(),
                };
                let control = controls::mapping_button(
                    icon,
                    selected == target.selection,
                    changed(target.selection, draft, saved),
                    Some(Message::Select(target.selection)),
                );
                content.push(pin(control).position(target.button.position()).into());
            }
            Stack::with_children(content)
                .width(width)
                .height(height)
                .into()
        })
        .height(Fill)
        .into()
    }
}

fn route_layout(size: Size, builtin: &Builtin) -> Layout {
    let (image, targets) = layout(size, builtin);
    let Size { width, height } = size;
    let face_bounds = targets
        .iter()
        .filter(|target| target.selection.is_face_button())
        .map(|target| target.source.bounds())
        .reduce(|bounds, other| bounds.union(&other));
    let mut routes: Vec<Vec<Point>> = Vec::with_capacity(targets.len());
    for target in &targets {
        let face_button = target.selection.is_face_button();
        let end = match target.side {
            Side::Left => Point::new(
                target.button.x + target.button.width,
                target.button.center_y(),
            ),
            Side::Right => Point::new(target.button.x, target.button.center_y()),
            Side::Top => Point::new(
                target.button.center_x(),
                target.button.y + target.button.height,
            ),
            Side::Bottom => Point::new(target.button.center_x(), target.button.y),
        };
        let mut obstacles: Vec<_> = targets
            .iter()
            .flat_map(|other| {
                let same_source = other.anchor.distance(target.anchor) < 0.1;
                [
                    (!same_source && (face_button || !other.selection.is_face_button()))
                        .then_some(other.source),
                    (other.selection != target.selection)
                        .then_some(Obstacle::Rectangle(other.button)),
                ]
                .into_iter()
                .flatten()
            })
            .collect();
        // 外部控件避开整个四主键区域；主键自身仍按单个圆形轮廓出线。
        if !face_button && let Some(bounds) = face_bounds {
            obstacles.push(Obstacle::Rectangle(bounds));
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
        links: None,
    }
}

/// 引线直接绘制少量三角形；尺寸或选择变化时更新，状态刷新复用 GPU 缓存。
fn link_mesh(layout: &Layout, selected: Selection) -> mesh::Cache {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for (target, route) in layout.targets.iter().zip(&layout.routes) {
        if route.len() < 2 {
            continue;
        }
        let active = target.selection == selected;
        let tint = if active {
            theme::blue()
        } else {
            theme::mapping_line()
        };
        let half_width = if active { 1.0 } else { 0.5 };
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

fn layout(size: Size, builtin: &Builtin) -> (Rectangle, Vec<Target>) {
    let canvas = &builtin.definition.canvas;
    let fit = (size.width / canvas.width).min(size.height / canvas.height);
    let board_width = canvas.width * fit;
    let board_height = canvas.height * fit;
    let offset = Point::new(
        (size.width - board_width) / 2.0,
        (size.height - board_height) / 2.0,
    );
    let image_width = (canvas.width - canvas.image_side_space) * fit;
    let shape = &builtin.geometry;
    let Rectangle {
        x: vx,
        y: vy,
        width: vw,
        height: vh,
    } = shape.bounds;
    let scale = image_width / vw;
    let image = Rectangle::new(
        Point::new(
            (size.width - image_width) / 2.0,
            offset.y + canvas.image_top * fit,
        ),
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
                        | Selection::Button(GamepadButton::DualSense(
                            DualSenseButton::L3 | DualSenseButton::R3
                        ))
                        | Selection::Button(GamepadButton::Xbox(
                            XboxButton::LeftStick | XboxButton::RightStick
                        ))
                ) {
                Obstacle::Circle {
                    center: anchor,
                    radius: source_width.max(source_height) * scale / 2.0 + padding,
                }
            } else {
                Obstacle::Rectangle(source_bounds)
            };
            let x = match control.position.side {
                Edge::Left => offset.x + control.position.x,
                Edge::Right => offset.x + board_width - control.position.x - canvas.button_size[0],
                Edge::Top | Edge::Bottom => size.width / 2.0 + control.position.x,
            };
            // 保留按钮尺寸和顶部/底部边界，图像等比缩放后重新生成45度引线。
            let y = offset.y
                + control.position.y * (board_height - canvas.button_size[1])
                    / (canvas.height - canvas.button_size[1]);
            // 保持40px按钮尺寸；矮画布先收缩列内留白，不能让相邻按钮重叠。
            let y = if matches!(control.position.side, Edge::Left | Edge::Right) {
                let column = builtin
                    .definition
                    .controls
                    .iter()
                    .filter(|other| other.position.side == control.position.side);
                let index = column
                    .clone()
                    .filter(|other| other.position.y < control.position.y)
                    .count();
                let count = column.count();
                let minimum = index as f32 * canvas.button_size[1];
                let spacing = (size.height - count as f32 * canvas.button_size[1]).max(0.0);
                y.clamp(minimum, minimum + spacing)
            } else {
                y
            };
            Target {
                selection,
                anchor,
                source,
                button: Rectangle::new(
                    Point::new(x, y),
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
mod tests {
    use super::*;
    use crate::devices::gamepad::DEVICES;

    const SIZES: [Size; 6] = [
        Size::new(560.0, 360.0),
        Size::new(622.0, 380.0),
        Size::new(622.0, 446.0),
        Size::new(720.0, 446.0),
        Size::new(944.0, 446.0),
        Size::new(1280.0, 700.0),
    ];

    #[test]
    #[ignore = "需要GPU的无窗口事件回归"]
    fn stick_rings_and_touchpad_halves_select_independently() {
        use iced::Event;
        use iced::advanced::{Shell, clipboard};

        let runtime = <iced::executor::Default as iced::executor::Executor>::new().unwrap();
        let renderer = runtime
            .block_on(<Renderer as renderer::Headless>::new(
                theme::FONT,
                theme::TEXT_SIZE.into(),
                Some("wgpu"),
            ))
            .expect("无窗口事件回归需要可用的GPU");
        for device in DEVICES {
            let diagram = Diagram::new(device);
            let profile = Layer::for_device(device);
            for size in SIZES {
                let (image, targets) = layout(size, &diagram.builtin);
                let mut view = diagram.view(Selection::LeftStick, &profile, &profile);
                let mut tree = Tree::new(&view);
                let node = view.as_widget_mut().layout(
                    &mut tree,
                    &renderer,
                    &layout::Limits::new(size, size),
                );
                let viewport = Rectangle::with_size(size);
                let scale = image.width / diagram.builtin.geometry.bounds.width;
                for (axis, press) in [
                    (Selection::LeftStick, "left_stick_press"),
                    (Selection::RightStick, "right_stick_press"),
                ] {
                    let pressed = Selection::parse(press, device).unwrap();
                    let inner = targets
                        .iter()
                        .find(|target| target.selection == axis)
                        .unwrap();
                    let outer = targets
                        .iter()
                        .find(|target| target.selection == pressed)
                        .unwrap();
                    let radius = (inner.shape.as_ref().unwrap().bounds().width
                        + outer.shape.as_ref().unwrap().bounds().width)
                        / 4.0
                        * scale;
                    for (point, expected) in [
                        (inner.anchor, axis),
                        (inner.anchor + Vector::new(radius, 0.0), pressed),
                    ] {
                        let mut messages = Vec::new();
                        view.as_widget_mut().update(
                            &mut tree,
                            &Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                            WidgetLayout::new(&node),
                            mouse::Cursor::Available(point),
                            &renderer,
                            &mut clipboard::Null,
                            &mut Shell::new(&mut messages),
                            &viewport,
                        );
                        assert!(
                            matches!(messages.as_slice(), [Message::Select(selected)] if *selected == expected),
                            "{} at {size:?}: {point:?} 应选择 {expected:?}，实际为 {messages:?}",
                            device.id
                        );
                    }
                }
                for target in targets
                    .iter()
                    .filter(|target| matches!(target.selection, Selection::Touchpad(_)))
                {
                    let mut messages = Vec::new();
                    view.as_widget_mut().update(
                        &mut tree,
                        &Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                        WidgetLayout::new(&node),
                        mouse::Cursor::Available(target.anchor),
                        &renderer,
                        &mut clipboard::Null,
                        &mut Shell::new(&mut messages),
                        &viewport,
                    );
                    assert!(
                        matches!(messages.as_slice(), [Message::Select(selected)] if *selected == target.selection),
                        "{} at {size:?}: 触摸板半区应独立选择 {:?}，实际为 {messages:?}",
                        device.id,
                        target.selection
                    );
                }
            }
        }
    }

    #[test]
    #[ignore = "需要GPU的纹理首帧回归"]
    fn every_selected_controller_texture_is_visible_on_its_first_frame() {
        use iced::advanced::renderer::Headless;

        let runtime = <iced::executor::Default as iced::executor::Executor>::new().unwrap();
        let mut renderer = runtime
            .block_on(<Renderer as Headless>::new(
                theme::FONT,
                theme::TEXT_SIZE.into(),
                Some("wgpu"),
            ))
            .unwrap();
        for device in DEVICES {
            let diagram = Diagram::new(device);
            let geometry = &diagram.builtin.geometry;
            let size = Size::new(
                377.25,
                377.25 * geometry.bounds.height / geometry.bounds.width,
            );
            let bounds = Rectangle::with_size(Size::new(
                size.width + 2.0 * IMAGE_PADDING,
                size.height + 2.0 * IMAGE_PADDING,
            ));
            for dpi in [1.0, 1.25, 1.5, 2.0] {
                for shape in diagram.builtin.shapes.iter().flatten() {
                    let mut view: Element<'_, Message> = geometry.view(size, Some(shape));
                    let mut tree = Tree::new(&view);
                    let node = view.as_widget_mut().layout(
                        &mut tree,
                        &renderer,
                        &layout::Limits::new(bounds.size(), bounds.size()),
                    );
                    renderer.reset(bounds);
                    view.as_widget().draw(
                        &tree,
                        &mut renderer,
                        &Theme::Dark,
                        &renderer::Style {
                            text_color: theme::text(),
                        },
                        WidgetLayout::new(&node),
                        mouse::Cursor::Unavailable,
                        &bounds,
                    );
                    let pixels = Headless::screenshot(
                        &mut renderer,
                        Size::new(
                            (bounds.width * dpi).ceil() as u32,
                            (bounds.height * dpi).ceil() as u32,
                        ),
                        dpi,
                        theme::background(),
                    );
                    let visible = pixels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .filter(|pixel| pixel[0] > 180 && pixel[1] > 180 && pixel[2] > 180)
                        .count();
                    assert!(
                        visible > 500,
                        "{} DPI={dpi} 切换选区的第一帧不能丢失手柄底图，实际亮色像素{visible}",
                        device.id
                    );
                }
            }
        }
    }

    #[test]
    fn embedded_layouts_cover_device_capabilities_without_overlapping_controls() {
        for device in DEVICES {
            let builtin = Builtin::load(device).unwrap();
            for (control, shape) in builtin.definition.controls.iter().zip(&builtin.shapes) {
                if let Some(shape) = shape {
                    assert!(
                        shape.contains(Point::from(source_geometry(control, Some(shape)).0)),
                        "{} 的 {:?} 连接点不在对应 SVG 轮廓内",
                        device.id,
                        control.control
                    );
                }
            }
            for size in SIZES {
                let (image, targets) = layout(size, &builtin);
                assert!(image.y >= 0.0 && image.y + image.height <= size.height);
                assert_eq!(
                    targets.len(),
                    device.buttons.len() + if device.is_xbox() { 2 } else { 3 }
                );
                for (index, target) in targets.iter().enumerate() {
                    assert!(
                        target.button.x >= 0.0
                            && target.button.x + target.button.width <= size.width
                    );
                    assert!(
                        target.button.y >= 0.0
                            && target.button.y + target.button.height <= size.height
                    );
                    for other in &targets[index + 1..] {
                        assert!(target.button.intersection(&other.button).is_none());
                    }
                }
            }
        }
    }

    #[test]
    fn external_controls_route_around_face_buttons_without_changing_x_departure() {
        for device in DEVICES {
            let builtin = Builtin::load(device).unwrap();
            for size in SIZES {
                let layout = route_layout(size, &builtin);
                let face_bounds = layout
                    .targets
                    .iter()
                    .filter(|target| target.selection.is_face_button())
                    .map(|target| target.source.bounds())
                    .reduce(|bounds, other| bounds.union(&other))
                    .unwrap();
                for (target, route) in layout.targets.iter().zip(&layout.routes) {
                    assert!(route.len() >= 2, "{} at {size:?}", target.selection.label());
                    if !target.selection.is_face_button() {
                        assert!(
                            route.windows(2).all(
                                |pair| !Obstacle::Rectangle(face_bounds).hits(pair[0], pair[1])
                            ),
                            "{} at {size:?}: 外部引线穿过四主键区域 {route:?}",
                            target.selection.label()
                        );
                    }
                    if target.selection == Selection::Button(XboxButton::X.into()) {
                        assert_eq!(route[0].x, route[1].x, "{size:?}: X键应先竖直出线");
                    }
                }
            }
        }
    }

    #[test]
    fn small_canvases_never_submit_empty_mesh_buffers() {
        for device in DEVICES {
            let builtin = Builtin::load(device).unwrap();
            let mut empty = false;
            for size in [
                Size::new(200.0, 200.0),
                Size::new(120.0, 30.0),
                Size::new(1.0, 1.0),
                Size::new(200.0, 0.0),
                Size::new(0.0, 200.0),
                Size::ZERO,
            ] {
                let layout = route_layout(size, &builtin);
                let cache = link_mesh(&layout, builtin.selections[0]);
                empty |= cache.is_empty();
                for mesh in cache.batch() {
                    assert!(!mesh.indices().is_empty(), "{} at {size:?}", device.id);
                    let mesh::Mesh::Solid { buffers, .. } = mesh else {
                        panic!("引线只使用纯色网格");
                    };
                    assert!(!buffers.vertices.is_empty());
                }
            }
            assert!(empty, "{} 的零空间应省略引线网格", device.id);
        }
    }

    #[test]
    fn all_controls_keep_a_route_when_resized() {
        let mut missing = Vec::new();
        for device in DEVICES {
            let builtin = Builtin::load(device).unwrap();
            for size in SIZES {
                let layout = route_layout(size, &builtin);
                for (target, route) in layout.targets.iter().zip(&layout.routes) {
                    if route.len() < 2 {
                        missing.push((device.id, size, target.selection));
                    }
                    assert!(
                        route.iter().all(|p| p.x >= 0.0
                            && p.x <= size.width
                            && p.y >= 0.0
                            && p.y <= size.height),
                        "{} at {size:?}: {route:?}",
                        target.selection.label()
                    );
                    if let Some(tail) = route.as_slice().last_chunk::<2>() {
                        let delta = tail[1] - tail[0];
                        let straight = match target.side {
                            Side::Left | Side::Right => {
                                delta.y.abs() < 0.001 && delta.x.abs() > 0.001
                            }
                            Side::Top | Side::Bottom => {
                                delta.x.abs() < 0.001 && delta.y.abs() > 0.001
                            }
                        };
                        assert!(
                            straight,
                            "{} at {size:?}: 斜线直接抵达按钮 {route:?}",
                            target.selection.label()
                        );
                    }
                    for edge in route.windows(2) {
                        let delta = edge[1] - edge[0];
                        assert!(
                            delta.x.abs() < 0.001
                                || delta.y.abs() < 0.001
                                || (delta.x.abs() - delta.y.abs()).abs() < 0.001,
                            "{} at {size:?}: {route:?}",
                            target.selection.label()
                        );
                    }
                }
            }
        }
        assert!(missing.is_empty(), "没有可行引线：{missing:?}");
    }
}
