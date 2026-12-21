//! 组装控件几何、SVG 命中与高亮、引线及实时缩放。

use std::collections::VecDeque;
use std::fmt;
use std::io;
use std::ops::Range;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;

use iced_controls::Element;
use iced_controls::button;
use iced_controls::graphics::SvgError;
use iced_controls::graphics::SvgGeometry;
use iced_controls::graphics::SvgImage;
use iced_controls::graphics::SvgRegion;
use iced_controls::graphics::SvgShape;
use iced_controls::graphics::leader;
use iced_controls::graphics::leader::Obstacle;
use iced_controls::graphics::leader::Side;
use iced_controls::interaction::Clipboard;
use iced_controls::interaction::Event;
use iced_controls::interaction::Shell;
use iced_controls::interaction::mouse;
use iced_controls::interaction::sensor;
use iced_controls::layout::Fill;
use iced_controls::layout::Length;
use iced_controls::layout::Point;
use iced_controls::layout::Rectangle;
use iced_controls::layout::Size;
use iced_controls::layout::Transformation;
use iced_controls::layout::Vector;
use iced_controls::layout::pin;
use iced_controls::layout::responsive;
use iced_controls::layout::space;
use iced_controls::layout::stack;
use iced_controls::render::CoreRenderer as _;
use iced_controls::render::Layout as WidgetLayout;
use iced_controls::render::Renderer;
use iced_controls::render::Widget;
use iced_controls::render::color;
use iced_controls::render::geometry;
use iced_controls::render::geometry::Renderer as _;
use iced_controls::render::layout;
use iced_controls::render::mesh;
use iced_controls::render::mesh::Renderer as _;
use iced_controls::render::renderer;
use iced_controls::render::strip_outline;
use iced_controls::render::widget::Tree;
use iced_controls::render::widget::tree;
use iced_controls::runtime::Task;
use iced_controls::style::Color;
use iced_controls::style::Theme;
use padnorm_core::integrations::output::Category;
use padnorm_core::integrations::output::Output;
use padnorm_core::mapping::GamepadButton;
use padnorm_core::mapping::Touchpads;
use padnorm_core::mapping::gamepad::models;
use padnorm_core::mapping::gamepad::models::DeviceDefinition;
use padnorm_core::mapping::gamepad::models::InputCapabilities;
use padnorm_core::mapping::gamepad::models::OutputKind;
use padnorm_core::settings::profile::Layer;
use padnorm_message::Text;
use padnorm_message::message;
use serde::Deserialize;

use super::super::Message;
use super::super::Selection;
use super::positions::BUTTON_PITCH;
use super::positions::BUTTON_ROW_HEIGHT;
use super::positions::CANVAS;
use super::positions::Groups;
use crate::assets::gamepad;
use crate::assets::keys::PluginButtonIcons;
use crate::assets::keys::target_icon;
use crate::ui::app::task::Operation;
use crate::ui::app::task::background_task;
use crate::ui::app::theme;
use crate::ui::app::theme::Palette;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Definition {
    /// 非按键标志的 SVG 元素，引线需避开它的可见范围。
    logo: Option<String>,
    layout: Groups,
    controls: Vec<Control>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Control {
    control: String,
    anchor: Option<[f32; 2]>,
    hit_size: Option<[f32; 2]>,
    /// 默认按控件名查找同名轮廓。分区共用完整轮廓，背键没有正面轮廓。
    shape_ids: Option<Vec<String>>,
    #[serde(flatten)]
    region: Option<SvgRegion>,
    #[serde(default = "enabled")]
    interactive: bool,
}

impl Control {
    fn shape_ids(&self) -> &[String] {
        self.shape_ids
            .as_deref()
            .unwrap_or_else(|| std::slice::from_ref(&self.control))
    }
}

fn enabled() -> bool {
    true
}

fn svg_error(error: SvgError) -> io::Error {
    let text = match error {
        SvgError::MeasurementBuffer => message::err_ui_svg_buffer(),
        SvgError::Empty => message::err_ui_svg_empty(),
        SvgError::MissingElement(id) => message::err_ui_svg_outline(&id),
        SvgError::MissingPath => message::err_ui_outline_path(),
        SvgError::HitRegion => message::err_ui_hit_region(),
        SvgError::InvalidTransform => message::err_ui_outline_transform(),
        SvgError::NonVector => message::err_ui_outline_vector(),
        _ => return io::Error::other(error),
    };
    io::Error::other(text)
}

struct PlacedControl {
    definition: Control,
    selection: Selection,
    shape: Option<Arc<SvgShape>>,
    side: Side,
    button: Rectangle,
}

struct Builtin {
    controls: Vec<PlacedControl>,
    geometry: SvgGeometry,
    logo: Option<Rectangle>,
    reference: OnceLock<Layout>,
    layouts: Mutex<VecDeque<Arc<Layout>>>,
}

fn controller_art(device: &DeviceDefinition) -> (&'static [u8], &'static str) {
    if device == &models::DUALSENSE {
        gamepad::DUALSENSE
    } else if device == &models::DUALSENSE_EDGE {
        gamepad::DUALSENSE_EDGE
    } else if device == &models::DUALSHOCK_4 {
        gamepad::DUALSHOCK_4
    } else if device == &models::NINTENDO_SWITCH_PRO {
        gamepad::NINTENDO_SWITCH_PRO
    } else if device == &models::NINTENDO_SWITCH_2_PRO {
        gamepad::NINTENDO_SWITCH_2_PRO
    } else if device == &models::STEAM_CONTROLLER {
        gamepad::STEAM_CONTROLLER
    } else {
        gamepad::XBOX_SERIES_S
    }
}

impl Builtin {
    fn load(
        device: &'static DeviceDefinition,
        touchpad_split: Touchpads<bool>,
    ) -> io::Result<Self> {
        let (svg, layout) = controller_art(device);
        let Definition {
            logo,
            layout,
            controls,
        } = serde_saphyr::from_str(layout).map_err(io::Error::other)?;
        let geometry = SvgGeometry::from_line_art(svg).map_err(svg_error)?;
        let logo = geometry
            .shape(logo.as_slice(), None)
            .map_err(svg_error)?
            .map(|shape| shape.bounds());
        let expected: Vec<_> =
            Selection::available(device.input_capabilities(), touchpad_split).collect();
        // 共用轮廓只排列默认控件，SDL 上报的布局外控件从属性栏选择。
        let active = |item: &Selection| expected.contains(item);
        let mut selections = Vec::new();
        let mut active_controls = Vec::new();
        for control in controls {
            let selection = Selection::parse(&control.control)?;
            if selections.contains(&selection) {
                return Err(io::Error::other(message::err_ui_layout_duplicate()));
            }
            if (control.interactive || control.region.is_some()) && control.shape_ids().is_empty() {
                return Err(io::Error::other(message::err_ui_layout_outline()));
            }
            let explicit_bounds = control.anchor.is_some() && control.hit_size.is_some();
            let shape_bounds = control.anchor.is_none()
                && control.hit_size.is_none()
                && !control.shape_ids().is_empty();
            if !explicit_bounds && !shape_bounds {
                return Err(io::Error::other(message::err_ui_layout_anchor()));
            }
            if active(&selection) {
                selections.push(selection);
                active_controls.push(control);
            }
        }
        if selections.len() != expected.len() {
            return Err(io::Error::other(message::err_ui_layout_incomplete()));
        }
        let positions = layout.positions(&selections, active)?;
        let controls = active_controls
            .into_iter()
            .zip(selections)
            .zip(positions)
            .map(|((definition, selection), (side, button))| {
                let shape = geometry
                    .shape(definition.shape_ids(), definition.region)
                    .map_err(svg_error)?;
                Ok(PlacedControl {
                    definition,
                    selection,
                    shape,
                    side,
                    button,
                })
            })
            .collect::<io::Result<_>>()?;
        Ok(Self {
            controls,
            geometry,
            logo,
            reference: OnceLock::new(),
            layouts: Mutex::default(),
        })
    }

    fn routed_layout(&self, size: Size) -> Arc<Layout> {
        #[expect(clippy::expect_used, reason = "布局缓存持锁期间失败时不复用部分状态")]
        let mut layouts = self.layouts.lock().expect("映射布局缓存锁未中毒");
        let layout = layouts
            .iter()
            .position(|layout| layout.size == size)
            .and_then(|index| layouts.remove(index))
            .unwrap_or_else(|| {
                let reference = self.reference.get_or_init(|| route_layout(self));
                Arc::new(reference.project(size))
            });
        layouts.push_front(layout.clone());
        layouts.truncate(2);
        layout
    }
}

#[derive(Clone)]
struct Target {
    selection: Selection,
    anchor: Point,
    source: Obstacle,
    face_radius: Option<f32>,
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

    fn link_edge_length(&self) -> f32 {
        match self.side {
            Side::Top | Side::Bottom => self.button.width,
            Side::Left | Side::Right => self.button.height,
        }
    }
}

/// 引线、纹理和光晕共用一次后台准备。快速变化只保留最后一个尚未开始的请求。
#[derive(Clone)]
pub(in crate::ui::pages::mapping) struct Diagram {
    device: &'static DeviceDefinition,
    frame: Option<Arc<Prepared>>,
    requested: Option<Request>,
    prepare: Operation<Request>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::ui) struct Request {
    size: Size,
    selection: Selection,
    touchpad_split: Touchpads<bool>,
    theme: theme::Palette,
}

impl Request {
    fn for_view(
        size: Size,
        selection: Selection,
        theme: theme::Palette,
        touchpad_split: Touchpads<bool>,
    ) -> Self {
        Self {
            size,
            selection,
            touchpad_split,
            theme,
        }
    }

    fn same_appearance(self, other: Self) -> bool {
        self.selection == other.selection
            && self.theme == other.theme
            && self.touchpad_split == other.touchpad_split
    }

    fn layout_size(self) -> Size {
        // 高度限制手柄缩放时，多出的横向留白只在绘制时用于居中。
        let fitted_width = (self.size.height / CANVAS.height) * CANVAS.width;
        Size::new(self.size.width.min(fitted_width), self.size.height)
    }
}

pub(in crate::ui) struct Prepared {
    request: Request,
    builtin: Arc<Builtin>,
    layout: Arc<Layout>,
    controller: SvgImage,
    raster_width: f32,
    links: LinkMeshes,
    presentation: Mutex<Option<(Arc<Layout>, LinkMeshes)>>,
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
        self.request.same_appearance(request) && self.layout.size == request.layout_size()
    }

    fn build(
        device: &'static DeviceDefinition,
        request: Request,
        previous: Option<Arc<Self>>,
    ) -> io::Result<Arc<Self>> {
        let builtin = match previous
            .as_ref()
            .filter(|frame| frame.request.touchpad_split == request.touchpad_split)
        {
            Some(previous) => previous.builtin.clone(),
            None => Arc::new(Builtin::load(device, request.touchpad_split)?),
        };
        let size = request.layout_size();
        let layout = builtin.routed_layout(size);
        let selected_shape = layout
            .targets
            .iter()
            .find(|target| target.selection == request.selection)
            .and_then(|target| target.shape.as_ref());
        const TEXTURE_STEP: f32 = 32.0;
        let width = ((layout.image.width / TEXTURE_STEP).round() * TEXTURE_STEP).max(TEXTURE_STEP);
        let palette = request.theme;
        let controller = builtin
            .geometry
            .prepare(theme::controller_style(palette), width, selected_shape)
            .map_err(svg_error)?;
        let colors = [palette.blue, palette.mapping_line];
        let links = previous
            .as_ref()
            .filter(|frame| {
                Arc::ptr_eq(&frame.layout, &layout)
                    && frame.request.selection == request.selection
                    && [frame.request.theme.blue, frame.request.theme.mapping_line] == colors
            })
            .map_or_else(
                || link_meshes(&layout, request.selection, colors, width),
                |frame| frame.links.clone(),
            );
        Ok(Arc::new(Self {
            request,
            builtin,
            layout,
            controller,
            raster_width: width,
            links,
            presentation: Mutex::default(),
        }))
    }

    fn presentation(&self, viewport: Size) -> (Arc<Layout>, LinkMeshes) {
        let request = Request {
            size: viewport,
            ..self.request
        };
        let size = request.layout_size();
        if self.layout.size == size || size.width <= 0.0 || size.height <= 0.0 {
            return (self.layout.clone(), self.links.clone());
        }
        #[expect(clippy::expect_used, reason = "视图缓存持锁期间失败时不复用部分状态")]
        let mut presentation = self.presentation.lock().expect("映射视图缓存锁未中毒");
        if let Some((layout, links)) = presentation
            .as_ref()
            .filter(|(layout, _)| layout.size == size)
        {
            return (layout.clone(), links.clone());
        }

        let layout = self.builtin.routed_layout(size);
        let palette = request.theme;
        let links = link_meshes(
            &layout,
            request.selection,
            [palette.blue, palette.mapping_line],
            self.raster_width,
        );
        *presentation = Some((layout.clone(), links.clone()));
        (layout, links)
    }
}

struct Layout {
    size: Size,
    image: Rectangle,
    logo: Option<Rectangle>,
    targets: Vec<Target>,
    routes: Vec<Vec<Point>>,
}

impl Layout {
    fn project(&self, size: Size) -> Self {
        const GAP: f32 = 20.0;
        let fit = (size.width / self.size.width).min(size.height / self.size.height);
        let mut first = f32::INFINITY;
        let mut last = f32::NEG_INFINITY;
        for target in &self.targets {
            if matches!(target.side, Side::Left | Side::Right) {
                let center = target.button.center_y();
                first = first.min(center);
                last = last.max(center);
            }
        }
        // 紧凑画布先收缩外围留白，给固定大小的按钮留出原有的列间距。
        let button = self.targets[0].button.size();
        let min_scale = button.height / BUTTON_PITCH;
        let scale = if last > first {
            let max_rows = (size.height - button.height) / (last - first);
            let max_width = (size.width - 2.0 * button.width) / self.image.width;
            fit.max(min_scale.min(max_rows).min(max_width))
        } else {
            fit
        };
        let mut offset_y = (size.height - self.size.height * scale) / 2.0;
        if first <= last {
            let min_y = button.height / 2.0 - first * scale;
            let max_y = size.height - button.height / 2.0 - last * scale;
            offset_y = offset_y.max(min_y).min(max_y);
        }
        let offset = Point::new((size.width - self.size.width * scale) / 2.0, offset_y);
        let center = offset + (self.image.center() - Point::ORIGIN) * scale;
        let mut image_scale = scale;
        let mut targets = self.targets.clone();
        // 顶部间距由图层栏提供，画布只在左右和底部留白。
        let canvas = self.size * scale;
        for target in &mut targets {
            let bounds = &mut target.button;
            let (available, span, image, thickness) = match target.side {
                Side::Left => (center.x, canvas.width, self.image.width, bounds.width),
                Side::Right => (
                    size.width - center.x,
                    canvas.width,
                    self.image.width,
                    bounds.width,
                ),
                Side::Top => (center.y, canvas.height, self.image.height, bounds.height),
                Side::Bottom => (
                    size.height - center.y,
                    canvas.height,
                    self.image.height,
                    bounds.height,
                ),
            };
            let room = (available - thickness - GAP).max(0.0);
            let padding = match target.side {
                Side::Top => 0.0,
                Side::Left | Side::Right | Side::Bottom => theme::PANEL_PADDING,
            };
            let desired = (span - 2.0 * (padding + thickness + GAP)) / image;
            let projected = desired.max(min_scale).min(2.0 * room / image);
            image_scale = image_scale.min(projected);
            let inset = (room - image * projected * 0.5).max(0.0);
            match target.side {
                Side::Left => bounds.x = inset,
                Side::Right => bounds.x = (size.width - bounds.width - inset).max(0.0),
                Side::Top => bounds.y = inset,
                Side::Bottom => bounds.y = (size.height - bounds.height - inset).max(0.0),
            }
        }

        // 组内中心距与手柄共用缩放比例，紧凑布局下保留按钮防重叠下限。
        let pitch_scale = image_scale.max(min_scale).min(scale);
        let point = |p: Point| center + (p - self.image.center()) * image_scale;
        let rect =
            |rect: Rectangle| Rectangle::new(point(rect.position()), rect.size() * image_scale);
        let mut routes = Vec::with_capacity(targets.len());
        for (target, route) in targets.iter_mut().zip(&self.routes) {
            let bounds = &mut target.button;
            let position = center + (bounds.center() - self.image.center()) * pitch_scale;
            match target.side {
                Side::Top | Side::Bottom => bounds.x = position.x - bounds.width / 2.0,
                Side::Left | Side::Right => bounds.y = position.y - bounds.height / 2.0,
            }
            target.anchor = point(target.anchor);
            target.face_radius = target.face_radius.map(|radius| radius * image_scale);
            target.source = match target.source {
                Obstacle::Rectangle(bounds) => Obstacle::Rectangle(rect(bounds)),
                Obstacle::ConvexHull(vertices) => Obstacle::ConvexHull(vertices.map(point)),
                Obstacle::Circle { center, radius } => Obstacle::Circle {
                    center: point(center),
                    radius: radius * image_scale,
                },
            };
            let mut route = if image_scale > 0.0 {
                route.iter().copied().map(point).collect::<Vec<_>>()
            } else {
                Vec::new()
            };
            leader::attach(
                &mut route,
                target.link_end(),
                target.side,
                target.link_edge_length(),
                image_scale < pitch_scale,
                target.shape.is_none(),
            );
            routes.push(route);
        }
        let logo = self.logo.map(rect);
        // 已绕行的引线按投影后的按钮与其他引线检查能否缩短。
        if self.routes.iter().any(|route| route.len() > 4) {
            let faces = face_center_hull(&targets);
            for (index, target) in targets.iter().enumerate() {
                if self.routes[index].len() <= 4 || routes[index].len() <= 4 {
                    continue;
                }
                let obstacles = route_obstacles(target, &targets, faces, logo);
                let occupied: Vec<_> = targets
                    .iter()
                    .zip(&routes)
                    .filter(|(other, _)| other.anchor.distance(target.anchor) >= 0.1)
                    .map(|(_, route)| route.clone())
                    .collect();
                if let Some(shorter) = leader::shorten_approach(
                    &routes[index],
                    target.link_end(),
                    target.side,
                    target.link_edge_length(),
                    &obstacles,
                    &occupied,
                ) {
                    routes[index] = shorter;
                }
            }
        }
        Self {
            size,
            image: rect(self.image),
            logo,
            targets,
            routes,
        }
    }
}

impl Diagram {
    pub(in crate::ui::pages::mapping) fn new(device: &'static DeviceDefinition) -> Self {
        Self {
            device,
            frame: None,
            requested: None,
            prepare: Operation::default(),
        }
    }

    pub(in crate::ui::pages::mapping) fn request(&mut self, request: Request) -> Task<Message> {
        if request.size.width < 8.0 || request.size.height < 8.0 {
            return Task::none();
        }
        self.requested = Some(request);
        self.start(None)
    }

    pub(in crate::ui::pages::mapping) fn ready(
        &mut self,
        result: Result<Arc<Prepared>, Text>,
        output: &Output,
    ) -> Task<Message> {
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
                output.error(Category::Mapping, error);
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
            background_task(
                padnorm_core::files::background::Background::Detached,
                move |_| Prepared::build(device, request, previous),
                Message::DiagramReady,
            )
        })
    }

    pub(in crate::ui::pages::mapping) fn has_frame(&self) -> bool {
        self.frame.is_some()
    }

    pub(in crate::ui::pages::mapping) fn deactivate(&mut self, keep_frame: bool) {
        // 取消待显示的请求，在途任务仍由 ready 收尾，迟到的结果不会重新占用缓存。
        self.requested = None;
        if keep_frame {
            self.retain_frame();
        } else {
            self.frame = None;
        }
    }

    pub(in crate::ui::pages::mapping) fn retain_frame(&self) {
        // 后台线程准备纹理时持锁，等回执到达后再清理，避免阻塞界面线程。
        if !self.prepare.running()
            && let Some(frame) = &self.frame
        {
            frame.builtin.geometry.retain_image(&frame.controller);
            if let Ok(mut layouts) = frame.builtin.layouts.lock() {
                layouts.retain(|layout| Arc::ptr_eq(layout, &frame.layout));
            }
            if let Ok(mut presentation) = frame.presentation.lock() {
                *presentation = None;
            }
        }
    }

    /// 切换型号时可以沿用旧图，尺寸和选区请求始终发给当前型号。
    pub(super) fn observe<'a>(
        &self,
        palette: Palette,
        selected: Selection,
        touchpad_split: Touchpads<bool>,
        content: Element<'a, Message>,
    ) -> Element<'a, Message> {
        let request = move |size| {
            Message::DiagramRequested(Box::new(Request::for_view(
                size,
                selected,
                palette,
                touchpad_split,
            )))
        };
        sensor(content)
            .key((self.device.id, selected, palette.revision(), touchpad_split))
            .on_show(request)
            .on_resize(request)
            .into()
    }

    #[expect(clippy::too_many_arguments, reason = "分别传入实体能力和虚拟输出型号")]
    pub(super) fn view<'a>(
        &'a self,
        palette: Palette,
        selected: Selection,
        touchpad_split: Touchpads<bool>,
        draft: &'a Layer,
        changed: &'a std::collections::BTreeSet<Selection>,
        capabilities: InputCapabilities,
        output: OutputKind,
        icons: &'a PluginButtonIcons,
    ) -> Element<'a, Message> {
        responsive(move |size| {
            // 新布局准备好前继续显示上一帧，保持底图和流光连续。
            let Some(frame) = self.frame.as_ref() else {
                return space().width(Fill).height(Fill).into();
            };
            if size.width <= 0.0 || size.height <= 0.0 {
                return space().width(Fill).height(Fill).into();
            }
            let (presented, links) = frame.presentation(size);
            let Layout { image, targets, .. } = presented.as_ref();
            let offset = Vector::new(
                (size.width - presented.size.width) / 2.0,
                (size.height - presented.size.height) / 2.0,
            );
            let image_position = image.position() + offset;
            let padding = frame.controller.display_padding(image.width);
            let draw_links = |layer| -> Element<'a, Message> {
                pin(Element::new(Links {
                    size: presented.size,
                    layer,
                }))
                .position(Point::ORIGIN + offset)
                .into()
            };
            let content = vec![
                pin(frame
                    .controller
                    .view_with_animation(image.size(), Some(crate::ui::app::svg_animation_status)))
                .position(image_position - Vector::new(padding, padding))
                .into(),
                draw_links(links.overlay),
            ];
            let selectable = |target: &Target| {
                target.selection.is_supported(capabilities)
                    && target.selection.is_active(touchpad_split)
            };
            // 同心轮廓的大区域先入栈，小区域优先命中，外圈仍可选择按压项。
            let mut hits: Vec<_> = targets
                .iter()
                .filter(|target| target.interactive && selectable(target))
                .filter_map(|target| target.shape.as_ref().map(|shape| (target, shape)))
                .collect();
            hits.sort_by(|(_, a), (_, b)| {
                let a = a.bounds();
                let b = b.bounds();
                (b.width * b.height).total_cmp(&(a.width * a.height))
            });
            let mut controls = Vec::with_capacity(hits.len() + targets.len());
            for (target, shape) in hits {
                let hit = shape.hit_area(
                    frame.builtin.geometry.bounds,
                    image.size(),
                    Some(Message::Select(target.selection)),
                );
                controls.push(pin(hit).position(image_position).into());
            }
            let stick_model = if output == self.device.default_output {
                self.device
            } else {
                output.model()
            };
            for target in targets {
                let icon = match target.selection {
                    Selection::Button(source) => {
                        #[expect(clippy::expect_used, reason = "统一映射草稿包含全部按键")]
                        let binding = draft.binding(source).expect("映射草稿包含图中的按钮绑定");
                        target_icon(
                            palette.mapping_icon_foreground,
                            &binding.target,
                            output,
                            self.device,
                            icons,
                        )
                    }
                    Selection::Touchpad(_) => target.selection.icon(palette, self.device).into(),
                    _ => target.selection.icon(palette, stick_model).into(),
                };
                let control = button::mapping(
                    palette,
                    icon,
                    selected == target.selection,
                    changed.contains(&target.selection),
                    selectable(target).then_some(Message::Select(target.selection)),
                );
                controls.push(
                    pin(control)
                        .position(target.button.position() + offset)
                        .into(),
                );
            }
            // 下层引线始终占位，选区切换时保留流光状态。光晕沿用页面的裁剪范围。
            let underlay = links.underlay.map_or_else(|| space().into(), draw_links);
            stack(content)
                .push_under(underlay)
                .push(Element::new(Controls(controls)))
                .width(size.width)
                .height(size.height)
                .into()
        })
        .height(Fill)
        .into()
    }
}

// 命中区不绘制，外围按钮互不重叠。共用一层，避免每个控件都清空整窗裁剪蒙版。
struct Controls<'a>(Vec<Element<'a, Message>>);

impl Widget<Message, Theme, Renderer> for Controls<'_> {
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
        layout: WidgetLayout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        // 按钮优先，其次是面积从小到大的 SVG 命中区。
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
        layout: WidgetLayout<'_>,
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
        layout: WidgetLayout<'_>,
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

const LEADER_HALF_WIDTH: f32 = 0.5;

fn face_center_hull(targets: &[Target]) -> Option<Obstacle> {
    let mut centers = targets
        .iter()
        .filter(|target| target.selection.is_face_button())
        .map(|target| target.anchor);
    let mut points = [Point::ORIGIN; 4];
    for point in &mut points {
        *point = centers.next()?;
    }
    Some(Obstacle::ConvexHull(points))
}

fn route_obstacles(
    target: &Target,
    targets: &[Target],
    face_hull: Option<Obstacle>,
    logo: Option<Rectangle>,
) -> Vec<Obstacle> {
    let mut obstacles: Vec<_> = targets
        .iter()
        .flat_map(|other| {
            let same_source = other.anchor.distance(target.anchor) < 0.1;
            let mut source = other.source;
            // 为引线留出半个线宽，避免描边压到主键。
            if other.selection.is_face_button()
                && let Obstacle::Circle { radius, .. } = &mut source
            {
                *radius += LEADER_HALF_WIDTH;
            }
            [
                (!same_source && other.shape.is_some()).then_some(source),
                (other.selection != target.selection).then_some(Obstacle::Rectangle(other.button)),
            ]
            .into_iter()
            .flatten()
        })
        .collect();
    // 主键自身可以向外出线，其他引线不能穿过四个键心围成的区域。
    if !target.selection.is_face_button()
        && let Some(hull) = face_hull
    {
        obstacles.push(hull);
    }
    if let Some(bounds) = logo {
        obstacles.push(Obstacle::Rectangle(bounds));
    }
    obstacles
}

fn route_layout(builtin: &Builtin) -> Layout {
    // 设计画布决定出线方向，紧凑布局只改变最终投影。
    let size = CANVAS;
    let (image, logo, targets) = reference_geometry(builtin);
    let Size { width, height } = size;
    let faces = face_center_hull(&targets);
    let mut routes: Vec<Vec<Point>> = Vec::with_capacity(targets.len());
    for target in &targets {
        let end = target.link_end();
        let mut obstacles = route_obstacles(target, &targets, faces, logo);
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
        logo,
        targets,
        routes,
    }
}

#[derive(Clone)]
struct LinkMeshes {
    underlay: Option<LinkLayer>,
    overlay: LinkLayer,
}

#[derive(Clone)]
struct LinkLayer {
    mesh: mesh::Cache,
    strips: Arc<[(Range<usize>, Color)]>,
}

/// 引线直接绘制少量三角形；尺寸或选择变化时更新，状态刷新复用 GPU 缓存。
fn link_meshes(
    layout: &Layout,
    selected: Selection,
    [accent, line]: [Color; 2],
    raster_width: f32,
) -> LinkMeshes {
    let [mut underlay, mut overlay] = std::array::from_fn(|_| {
        (
            mesh::Indexed {
                vertices: Vec::new(),
                indices: Vec::new(),
            },
            Vec::new(),
        )
    });
    // 按压外圈必须盖住同心摇杆轴的普通引线，避免描边被横穿。
    let underlaid_axis = match selected {
        Selection::Button(GamepadButton::LeftStick) => Some(Selection::LeftStick),
        Selection::Button(GamepadButton::RightStick) => Some(Selection::RightStick),
        _ => None,
    };
    let routes = layout.targets.iter().zip(&layout.routes);
    let highlighted = routes
        .clone()
        .filter(|(target, _)| target.selection == selected);
    let normal = routes.filter(|(target, _)| target.selection != selected);
    let outline = SvgImage::outline_half_width(layout.image.width, raster_width);
    // 选中引线最后绘制，重叠段也保留高亮色。
    for (target, route) in normal.chain(highlighted) {
        if route.len() < 2 {
            continue;
        }
        let active = target.selection == selected;
        let tint = if active { accent } else { line };
        let (cap, route) = if let Some(radius) = target.face_radius {
            // 高亮描边与引线同色，在描边外半部相接可避免两层抗锯齿之间露底。
            let contact = radius + if active { outline * 0.5 } else { outline };
            let Some((cap, route)) = clip_round_cap(route, target.anchor, contact, active) else {
                continue;
            };
            (Some(cap), route)
        } else {
            (None, route.as_slice())
        };
        let first = cap.map_or(route[0], |[a, b]| a + (b - a) * 0.5);
        let (mesh::Indexed { vertices, indices }, strips) =
            if underlaid_axis == Some(target.selection) {
                &mut underlay
            } else {
                &mut overlay
            };
        let base = vertices.len();
        let normal = |a: Point, b: Point| {
            let delta = b - a;
            Vector::new(-delta.y, delta.x) / delta.x.hypot(delta.y)
        };
        let mut before = first;
        for (index, point) in std::iter::once(first)
            .chain(route[1..].iter().copied())
            .enumerate()
        {
            let offset = if index == 0 {
                normal(point, route[1])
            } else if index + 1 == route.len() {
                normal(before, point)
            } else {
                let a = normal(before, point);
                let b = normal(point, route[index + 1]);
                (a + b) / (1.0 + a.x * b.x + a.y * b.y)
            };
            // 斜线的平端向按钮底下延长半个线宽，避免边缘露出三角形缝隙。
            let point = if index + 1 == route.len() && offset.x != 0.0 && offset.y != 0.0 {
                point + Vector::new(offset.y, -offset.x) * LEADER_HALF_WIDTH
            } else {
                point
            };
            // 实际线宽由网格定义，边缘覆盖率交给窗口的 MSAA。
            let ends = match cap {
                Some(ends) if index == 0 => ends,
                _ => [LEADER_HALF_WIDTH, -LEADER_HALF_WIDTH]
                    .map(|distance| point + offset * distance),
            };
            for position in ends {
                vertices.push(mesh::SolidVertex2D {
                    position: [position.x, position.y],
                    color: color::pack(tint),
                });
            }
            if index > 0 {
                let next = (base + index * 2) as u32;
                indices.extend([next - 2, next - 1, next, next, next - 1, next + 1]);
            }
            before = point;
        }
        strips.push((base..vertices.len(), tint));
    }
    let cached = |(buffers, strips): (mesh::Indexed<_>, Vec<_>)| {
        // 无可行引线时不生成空网格，GPU 上传要求顶点和索引缓冲非空。
        let mesh = if buffers.indices.is_empty() {
            mesh::Cache::new(Arc::from([]))
        } else {
            mesh::Cache::new(Arc::from([mesh::Mesh::Solid {
                buffers,
                transformation: Transformation::IDENTITY,
                clip_bounds: Rectangle::with_size(layout.size),
            }]))
        };
        LinkLayer {
            mesh,
            strips: strips.into(),
        }
    };
    LinkMeshes {
        underlay: (!underlay.0.indices.is_empty()).then(|| cached(underlay)),
        overlay: cached(overlay),
    }
}

/// 先找整条线宽出界的线段。高亮线头的两边分别贴合圆弧，避免斜接时远侧露底。
fn clip_round_cap(
    route: &[Point],
    center: Point,
    radius: f32,
    active: bool,
) -> Option<([Point; 2], &[Point])> {
    for (index, [from, to]) in route.array_windows::<2>().enumerate() {
        let segment = *to - *from;
        let length = segment.x.hypot(segment.y);
        if length <= 1e-4 {
            continue;
        }
        let direction = segment / length;
        let normal = Vector::new(-direction.y, direction.x);
        let offset = center - *from;
        let along = offset.x * direction.x + offset.y * direction.y;
        let across = offset.x * normal.x + offset.y * normal.y;
        let exit_at = |distance: f32| {
            let chord_squared = radius * radius - distance * distance;
            (chord_squared >= 0.0).then(|| along + chord_squared.sqrt())
        };
        let nearest = (across.abs() - LEADER_HALF_WIDTH).max(0.0);
        let exit = exit_at(nearest).unwrap_or(0.0);
        if exit < length - 1e-4 {
            let cap = [LEADER_HALF_WIDTH, -LEADER_HALF_WIDTH].map(|side| {
                let end = if active {
                    // 折点刚露出时，一侧的交点可能在当前线段起点之前。
                    exit_at(across - side).unwrap_or(exit)
                } else {
                    exit.max(0.0)
                };
                *from + direction * end + normal * side
            });
            return Some((cap, &route[index..]));
        }
    }
    None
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
    layer: LinkLayer,
}

impl Widget<Message, Theme, Renderer> for Links {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<geometry::Cache<Renderer>>()
    }

    fn state(&self) -> tree::State {
        tree::State::new((self.layer.mesh.id(), geometry::Cache::<Renderer>::new()))
    }

    fn diff(&self, tree: &mut Tree) {
        let (id, cache) = tree
            .state
            .downcast_mut::<(mesh::Id, geometry::Cache<Renderer>)>();
        if *id != self.layer.mesh.id() {
            *id = self.layer.mesh.id();
            cache.clear();
        }
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.size.width.into(), self.size.height.into())
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, _: &layout::Limits) -> layout::Node {
        layout::Node::new(self.size)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: WidgetLayout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
        renderer.with_translation(layout.position() - Point::ORIGIN, |renderer| {
            if renderer.is_software() {
                let [mesh::Mesh::Solid { buffers, .. }] = self.layer.mesh.batch() else {
                    return;
                };
                // 复用同一批引线，避免软件渲染器把静止的线条也算进每帧的重绘区域。
                let (_, cache) = tree
                    .state
                    .downcast_ref::<(mesh::Id, geometry::Cache<Renderer>)>();
                let geometry = cache.draw(renderer, self.size, |frame| {
                    for (range, tint) in self.layer.strips.iter() {
                        frame.fill(&strip_outline(&buffers.vertices[range.clone()]), *tint);
                    }
                });
                renderer.draw_geometry(geometry);
            } else {
                renderer.draw_mesh_cache(self.layer.mesh.clone());
            }
        });
    }
}

fn reference_geometry(builtin: &Builtin) -> (Rectangle, Option<Rectangle>, Vec<Target>) {
    let shape = &builtin.geometry;
    let Rectangle {
        x: vx,
        y: vy,
        width: vw,
        height: vh,
    } = shape.bounds;
    // 上下各留一行按钮的空间给外发光，各型号按可见高度等比居中。
    let height = CANVAS.height - 2.0 * BUTTON_ROW_HEIGHT;
    let scale = height / vh;
    let width = vw * scale;
    let image = Rectangle::new(
        Point::new((CANVAS.width - width) / 2.0, BUTTON_ROW_HEIGHT),
        Size::new(width, height),
    );
    let transform =
        |[x, y]: [f32; 2]| Point::new(image.x + (x - vx) * scale, image.y + (y - vy) * scale);
    let logo = builtin
        .logo
        .map(|bounds| Rectangle::new(transform([bounds.x, bounds.y]), bounds.size() * scale));
    let targets = builtin
        .controls
        .iter()
        .map(|control| {
            let selection = control.selection;
            let (anchor, [source_width, source_height]) =
                source_geometry(&control.definition, control.shape.as_deref());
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
            Target {
                selection,
                anchor,
                source,
                face_radius: selection
                    .is_face_button()
                    .then_some(source_width.max(source_height) * scale / 2.0),
                button: control.button,
                side: control.side,
                shape: control.shape.clone(),
                interactive: control.definition.interactive,
            }
        })
        .collect();
    (image, logo, targets)
}

#[expect(
    clippy::expect_used,
    reason = "布局解析已校验 SVG 轮廓或显式连接点和命中范围"
)]
fn source_geometry(control: &Control, shape: Option<&SvgShape>) -> ([f32; 2], [f32; 2]) {
    if let (Some(anchor), Some(hit_size)) = (control.anchor, control.hit_size) {
        return (anchor, hit_size);
    }
    let bounds = shape.expect("自动计算范围的控件必须有 SVG 轮廓").bounds();
    (
        [bounds.center_x(), bounds.center_y()],
        [bounds.width, bounds.height],
    )
}

#[cfg(test)]
#[path = "../../../../../tests/src/ui/pages/mapping/view/diagram_test.rs"]
mod tests;
