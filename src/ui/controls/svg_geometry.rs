//! 从 SVG 提取可见范围与命中轮廓，显示纹理按所需清晰度生成并复用。

use std::{
    collections::{HashMap, VecDeque},
    fmt::Write,
    io,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

use iced::advanced::{Clipboard, Layout, Shell, Widget, image, layout, renderer, widget::Tree};
use iced::widget::{Shader, Stack, shader};
use iced::{Element, Event, Length, Point, Rectangle, Renderer, Size, Theme, mouse, wgpu, window};
use resvg::{tiny_skia, usvg};
use serde::Deserialize;

pub(in crate::ui) const IMAGE_PADDING: f32 = 42.0;
const OUTLINE_PADDING: f32 = 3.0;
const OUTLINE_WIDTH: f32 = 2.0;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::ui) enum HorizontalHalf {
    Left,
    Right,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::ui) enum DpadSector {
    Up,
    Right,
    Down,
    Left,
}

pub(in crate::ui) struct SvgGeometry {
    pub bounds: Rectangle,
    tree: usvg::Tree,
    glow: Mutex<Option<RenderedGlow>>,
    image: Mutex<Option<RenderedImage>>,
}

struct RenderedGlow {
    width: f32,
    revision: u64,
    pixmap: tiny_skia::Pixmap,
    flow: Arc<FlowMap>,
}

struct RenderedImage {
    revision: u64,
    width: f32,
    selected: Option<Arc<SvgShape>>,
    handle: iced::advanced::image::Handle,
}

/// 同一份 SVG 路径同时决定选中轮廓与鼠标命中区域。
pub(in crate::ui) struct SvgShape {
    handle: Mutex<Option<(f32, u64, iced::widget::svg::Handle)>>,
    paths: Vec<tiny_skia::Path>,
    bounds: Rectangle,
    mask: tiny_skia::Mask,
    half: Option<HorizontalHalf>,
    sector: Option<[Point; 3]>,
}

impl SvgGeometry {
    pub fn view<'a, Message: 'a>(
        &self,
        size: Size,
        selected: Option<&Arc<SvgShape>>,
    ) -> Element<'a, Message> {
        let handle = self.image(size.width, selected);
        let size = Size::new(
            size.width + 2.0 * IMAGE_PADDING,
            size.height + 2.0 * IMAGE_PADDING,
        );
        Stack::with_children([
            Shader::new(FlowProgram(
                self.glow.lock().unwrap().as_ref().unwrap().flow.clone(),
            ))
            .width(size.width)
            .height(size.height)
            .into(),
            Element::new(ControllerImage {
                handle,
                size,
                allocation: OnceLock::new(),
            }),
        ])
        .into()
    }

    /// 只在加载素材时执行；页面缓存结果，缩放时只变换坐标。
    pub fn from_svg(bytes: &[u8]) -> io::Result<Self> {
        let tree =
            usvg::Tree::from_data(bytes, &usvg::Options::default()).map_err(io::Error::other)?;
        let size = Size::new(tree.size().width(), tree.size().height());
        // 用有界精度栅格测量实际可见范围；显示纹理在页面需要时生成。
        let scale = (2048.0 / size.width.max(size.height)).min(2.0);
        let width = (size.width * scale).ceil() as u32 + 8;
        let height = (size.height * scale).ceil() as u32 + 8;
        let mut pixmap = tiny_skia::Pixmap::new(width, height)
            .ok_or_else(|| io::Error::other(i18n!(err_ui_svg_buffer)))?;
        let transform = tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, 4.0, 4.0);
        resvg::render(&tree, transform, &mut pixmap.as_mut());
        let mut bounds = (width, height, 0, 0);
        for (index, pixel) in pixmap.pixels().iter().enumerate() {
            if pixel.alpha() > 0 {
                let x = index as u32 % width;
                let y = index as u32 / width;
                bounds.0 = bounds.0.min(x);
                bounds.1 = bounds.1.min(y);
                bounds.2 = bounds.2.max(x + 1);
                bounds.3 = bounds.3.max(y + 1);
            }
        }
        if bounds.0 >= bounds.2 || bounds.1 >= bounds.3 {
            return Err(io::Error::other(i18n!(err_ui_svg_empty)));
        }
        let bounds = Rectangle::new(
            Point::new(
                (bounds.0 as f32 - 4.0) / scale,
                (bounds.1 as f32 - 4.0) / scale,
            ),
            Size::new(
                (bounds.2 - bounds.0) as f32 / scale,
                (bounds.3 - bounds.1) as f32 / scale,
            ),
        );
        Ok(Self {
            bounds,
            tree,
            glow: Mutex::new(None),
            image: Mutex::new(None),
        })
    }

    /// 路径随显示尺寸缩放，描边保持素材原始逻辑像素宽度。
    pub fn image(
        &self,
        width: f32,
        selected: Option<&Arc<SvgShape>>,
    ) -> iced::advanced::image::Handle {
        let mut cached = self.image.lock().unwrap();
        let revision = crate::ui::theme::revision();
        if cached.as_ref().is_none_or(|previous| {
            previous.revision != revision
                || previous.width != width
                || previous.selected.as_ref().map(Arc::as_ptr) != selected.map(Arc::as_ptr)
        }) {
            // 双倍尺寸栅格化保留抗锯齿，留白容纳手柄外侧的光晕。
            let scale = width / self.bounds.width;
            let pixels = ((width + 2.0 * IMAGE_PADDING) * 2.0).ceil() as u32;
            let height = ((self.bounds.height * scale + 2.0 * IMAGE_PADDING) * 2.0).ceil() as u32;
            let transform = tiny_skia::Transform::from_row(
                scale * 2.0,
                0.0,
                0.0,
                scale * 2.0,
                (IMAGE_PADDING - self.bounds.x * scale) * 2.0,
                (IMAGE_PADDING - self.bounds.y * scale) * 2.0,
            );
            let mut glow = self.glow.lock().unwrap();
            if glow
                .as_ref()
                .is_none_or(|previous| previous.width != width || previous.revision != revision)
            {
                let mut linework =
                    tiny_skia::Pixmap::new(pixels, height).expect("手柄显示纹理尺寸必须有效");
                render_fixed_strokes(self.tree.root(), transform, &mut linework);
                let (pixmap, field) = render_outer_glow(&linework);
                let flow = Arc::new(FlowMap::new(&field, &pixmap));
                *glow = Some(RenderedGlow {
                    width,
                    revision,
                    pixmap,
                    flow,
                });
            }
            let mut pixmap = glow.as_ref().unwrap().pixmap.clone();
            drop(glow);
            render_fixed_strokes(self.tree.root(), transform, &mut pixmap);
            if let Some(shape) = selected {
                let handle = shape.handle(scale);
                let iced::advanced::svg::Data::Bytes(bytes) = handle.data() else {
                    unreachable!("高亮始终来自内存")
                };
                let tree = usvg::Tree::from_data(bytes, &usvg::Options::default())
                    .expect("高亮路径必须有效");
                let bounds = shape.display_bounds(scale);
                // 与底图共用纹理和亚像素坐标，避免独立 SVG 控件再次取整、缩放。
                resvg::render(
                    &tree,
                    tiny_skia::Transform::from_row(
                        scale * 2.0,
                        0.0,
                        0.0,
                        scale * 2.0,
                        (IMAGE_PADDING + (bounds.x - self.bounds.x) * scale) * 2.0,
                        (IMAGE_PADDING + (bounds.y - self.bounds.y) * scale) * 2.0,
                    ),
                    &mut pixmap.as_mut(),
                );
            }
            *cached = Some(RenderedImage {
                revision,
                width,
                selected: selected.cloned(),
                handle: image_handle(&pixmap),
            });
        }
        cached.as_ref().unwrap().handle.clone()
    }

    pub fn shape(
        &self,
        ids: &[String],
        half: Option<HorizontalHalf>,
        sector: Option<DpadSector>,
    ) -> io::Result<Option<Arc<SvgShape>>> {
        if ids.is_empty() {
            return Ok(None);
        }
        let mut paths = Vec::new();
        for id in ids {
            let node = self
                .tree
                .node_by_id(id)
                .ok_or_else(|| io::Error::other(i18n!(err_ui_svg_outline, id = id)))?;
            collect_paths(node, &mut paths)?;
        }
        let first = paths
            .first()
            .ok_or_else(|| io::Error::other(i18n!(err_ui_outline_path)))?
            .bounds();
        let mut bounds = Rectangle::new(
            Point::new(first.x(), first.y()),
            Size::new(first.width(), first.height()),
        );
        for path in &paths[1..] {
            let rect = path.bounds();
            bounds = bounds.union(&Rectangle::new(
                Point::new(rect.x(), rect.y()),
                Size::new(rect.width(), rect.height()),
            ));
        }
        let middle = bounds.center_x();
        bounds = Rectangle::new(
            Point::new(bounds.x.floor() - 3.0, bounds.y.floor() - 3.0),
            Size::new(bounds.width.ceil() + 6.0, bounds.height.ceil() + 6.0),
        );
        let sector = sector.map(|direction| {
            let middle = bounds.center();
            let top_left = bounds.position();
            let top_right = Point::new(bounds.x + bounds.width, bounds.y);
            let bottom_left = Point::new(bounds.x, bounds.y + bounds.height);
            let bottom_right = Point::new(bounds.x + bounds.width, bounds.y + bounds.height);
            match direction {
                DpadSector::Up => [middle, top_left, top_right],
                DpadSector::Right => [middle, top_right, bottom_right],
                DpadSector::Down => [middle, bottom_right, bottom_left],
                DpadSector::Left => [middle, bottom_left, top_left],
            }
        });
        // 从实际矢量轮廓中线分区；局部视口与命中蒙版使用同一裁剪范围。
        match half {
            Some(HorizontalHalf::Left) => bounds.width = middle - bounds.x,
            Some(HorizontalHalf::Right) => {
                bounds.width -= middle - bounds.x;
                bounds.x = middle;
            }
            None => {}
        }
        let mut mask = tiny_skia::Mask::new(
            (bounds.width * 2.0).ceil() as u32,
            (bounds.height * 2.0).ceil() as u32,
        )
        .ok_or_else(|| io::Error::other(i18n!(err_ui_hit_region)))?;
        let transform =
            tiny_skia::Transform::from_row(2.0, 0.0, 0.0, 2.0, -bounds.x * 2.0, -bounds.y * 2.0);
        for path in &paths {
            mask.fill_path(path, tiny_skia::FillRule::EvenOdd, true, transform);
            if let Some(outline) = path.stroke(
                &tiny_skia::Stroke {
                    width: 3.0,
                    ..Default::default()
                },
                2.0,
            ) {
                mask.fill_path(&outline, tiny_skia::FillRule::Winding, true, transform);
            }
        }
        if let Some([a, b, c]) = sector {
            let mut clip = tiny_skia::PathBuilder::new();
            clip.move_to(a.x, a.y);
            clip.line_to(b.x, b.y);
            clip.line_to(c.x, c.y);
            clip.close();
            // 圆盘十字键按对角线分为四区，高亮与点击采用同一裁剪轮廓。
            mask.intersect_path(
                &clip.finish().unwrap(),
                tiny_skia::FillRule::Winding,
                true,
                transform,
            );
        }
        Ok(Some(Arc::new(SvgShape {
            handle: Mutex::new(None),
            paths,
            bounds,
            mask,
            half,
            sector,
        })))
    }
}

fn image_handle(pixmap: &tiny_skia::Pixmap) -> image::Handle {
    // 合成使用预乘颜色，交给 Iced 前统一还原，保留底图与高亮边缘的抗锯齿。
    let rgba = pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let color = pixel.demultiply();
            [color.red(), color.green(), color.blue(), color.alpha()]
        })
        .collect::<Vec<_>>();
    image::Handle::from_rgba(pixmap.width(), pixmap.height(), rgba)
}

/// 复用光晕的等高线，将闭合轮廓的累计弧长传递到邻近像素。
#[derive(Debug)]
struct FlowMap {
    width: u32,
    height: u32,
    pixels: Vec<[f32; 4]>,
}

impl FlowMap {
    fn new(field: &[f32], glow: &tiny_skia::Pixmap) -> Self {
        let width = glow.width() as usize;
        let height = glow.height() as usize;
        let contour = glow_contour(field, width, height);
        let mut pixels = vec![[0.0; 4]; width * height];
        if !contour.is_empty() {
            let perimeter: f32 = contour
                .iter()
                .zip(contour.iter().cycle().skip(1))
                .map(|(a, b)| a.distance(*b))
                .sum();
            // 在低分辨率网格上扩散相位，避免逐个显示像素求解；只在生成纹理时运行。
            const STEP: usize = 16;
            let columns = width.div_ceil(STEP) + 1;
            let rows = height.div_ceil(STEP) + 1;
            let mut phases = vec![[f32::NAN; 2]; columns * rows];
            let mut fixed = vec![false; phases.len()];
            let mut seeds = Vec::with_capacity(contour.len());
            let mut queue = VecDeque::new();
            let mut distance = 0.0;
            for (a, b) in contour.iter().zip(contour.iter().cycle().skip(1)) {
                let x = a.x.round() as usize;
                let y = a.y.round() as usize;
                let angle = distance / perimeter * std::f32::consts::TAU;
                let phase = [angle.cos(), angle.sin()];
                seeds.push((y * width + x, phase));
                let index = ((y + STEP / 2) / STEP) * columns + (x + STEP / 2) / STEP;
                if !fixed[index] {
                    fixed[index] = true;
                    phases[index] = phase;
                    queue.push_back(index);
                }
                distance += a.distance(*b);
            }
            while let Some(index) = queue.pop_front() {
                let x = index % columns;
                let y = index / columns;
                for next in [
                    (x > 0).then(|| index - 1),
                    (x + 1 < columns).then(|| index + 1),
                    (y > 0).then(|| index - columns),
                    (y + 1 < rows).then(|| index + columns),
                ]
                .into_iter()
                .flatten()
                {
                    if phases[next][0].is_nan() {
                        phases[next] = phases[index];
                        queue.push_back(next);
                    }
                }
            }
            smooth_flow_phases(&mut phases, &fixed, columns);
            for (index, (pixel, alpha)) in pixels.iter_mut().zip(glow.pixels()).enumerate() {
                let x = index % width;
                let y = index / width;
                let base = (y / STEP) * columns + x / STEP;
                let fx = (x % STEP) as f32 / STEP as f32;
                let fy = (y % STEP) as f32 / STEP as f32;
                for channel in 0..2 {
                    let top = phases[base][channel] * (1.0 - fx) + phases[base + 1][channel] * fx;
                    let bottom = phases[base + columns][channel] * (1.0 - fx)
                        + phases[base + columns + 1][channel] * fx;
                    pixel[channel] = top * (1.0 - fy) + bottom * fy;
                }
                pixel[2] = alpha.alpha() as f32 / 255.0;
            }
            // 恢复原始像素上的弧长约束，保持主轮廓的速度和首尾连续性。
            for (index, phase) in seeds {
                pixels[index][..2].copy_from_slice(&phase);
            }
        }
        Self {
            width: width as u32,
            height: height as u32,
            pixels,
        }
    }
}

fn smooth_flow_phases(phases: &mut Vec<[f32; 2]>, fixed: &[bool], columns: usize) {
    // 固定主轮廓边界，对cos/sin做局部调和松弛，软化最近源分区的硬接缝。
    let rows = phases.len() / columns;
    let mut scratch = phases.clone();
    for _ in 0..32 {
        for (index, value) in scratch.iter_mut().enumerate() {
            if fixed[index] {
                continue;
            }
            let x = index % columns;
            let y = index / columns;
            let mut sum = [0.0; 2];
            let mut count = 0.0;
            for next in [
                (x > 0).then(|| index - 1),
                (x + 1 < columns).then(|| index + 1),
                (y > 0).then(|| index - columns),
                (y + 1 < rows).then(|| index + columns),
            ]
            .into_iter()
            .flatten()
            {
                sum[0] += phases[next][0];
                sum[1] += phases[next][1];
                count += 1.0;
            }
            *value = [sum[0] / count, sum[1] / count];
        }
        std::mem::swap(phases, &mut scratch);
    }
}

fn glow_contour(field: &[f32], width: usize, height: usize) -> Vec<Point> {
    // 在模糊后的实体场上取同一等高线，连接线稿间的小断口并保留握把与凹边。
    const LEVEL: f32 = 96.0;
    let mut nodes: HashMap<usize, (Point, Vec<usize>)> = HashMap::new();
    for y in 0..height - 1 {
        for x in 0..width - 1 {
            let corners = [
                y * width + x,
                y * width + x + 1,
                (y + 1) * width + x + 1,
                (y + 1) * width + x,
            ];
            let inside = corners.map(|index| field[index] >= LEVEL);
            if inside.iter().all(|&value| value == inside[0]) {
                continue;
            }
            let mut crossings = Vec::with_capacity(4);
            for (edge, (a, b)) in [(0, 1), (1, 2), (3, 2), (0, 3)].into_iter().enumerate() {
                if inside[a] == inside[b] {
                    continue;
                }
                let a = corners[a];
                let b = corners[b];
                let t = (LEVEL - field[a]) / (field[b] - field[a]);
                let ax = (a % width) as f32;
                let ay = (a / width) as f32;
                let point = Point::new(
                    ax + ((b % width) as f32 - ax) * t,
                    ay + ((b / width) as f32 - ay) * t,
                );
                let id = match edge {
                    0 => 2 * corners[0],
                    1 => 2 * corners[1] + 1,
                    2 => 2 * corners[3],
                    _ => 2 * corners[0] + 1,
                };
                crossings.push((id, point));
            }
            let pairs: &[(usize, usize)] = match crossings.len() {
                2 => &[(0, 1)],
                4 if inside[0]
                    == (corners.iter().map(|&i| field[i]).sum::<f32>() / 4.0 >= LEVEL) =>
                {
                    &[(0, 1), (2, 3)]
                }
                4 => &[(0, 3), (1, 2)],
                _ => &[],
            };
            for &(a, b) in pairs {
                let (a, ap) = crossings[a];
                let (b, bp) = crossings[b];
                nodes.entry(a).or_insert_with(|| (ap, Vec::new())).1.push(b);
                nodes.entry(b).or_insert_with(|| (bp, Vec::new())).1.push(a);
            }
        }
    }
    let mut contour = Vec::new();
    let mut largest_area = 0.0;
    while let Some(&start) = nodes.keys().next() {
        let mut current = start;
        let mut previous = start;
        let mut route = Vec::new();
        loop {
            let (point, neighbors) = nodes.remove(&current).expect("等高线必须闭合");
            route.push(point);
            let next = *neighbors
                .iter()
                .find(|&&next| next != previous)
                .expect("等高线顶点必须有两个邻点");
            if next == start {
                break;
            }
            previous = current;
            current = next;
        }
        let area: f32 = route
            .iter()
            .zip(route.iter().cycle().skip(1))
            .map(|(a, b)| a.x * b.y - b.x * a.y)
            .sum();
        if area.abs() > largest_area {
            largest_area = area.abs();
            if area < 0.0 {
                route.reverse();
            }
            let first = (0..route.len())
                .min_by(|&a, &b| {
                    route[a]
                        .y
                        .total_cmp(&route[b].y)
                        .then(route[a].x.total_cmp(&route[b].x))
                })
                .unwrap();
            route.rotate_left(first);
            contour = route;
        }
    }
    contour
}

struct FlowProgram(Arc<FlowMap>);

struct FlowAnimation {
    start: Instant,
    elapsed: f32,
}

impl Default for FlowAnimation {
    fn default() -> Self {
        Self {
            start: Instant::now(),
            elapsed: 0.0,
        }
    }
}

impl<Message> shader::Program<Message> for FlowProgram {
    type State = FlowAnimation;
    type Primitive = FlowPrimitive;

    fn update(
        &self,
        state: &mut Self::State,
        event: &Event,
        _: Rectangle,
        _: mouse::Cursor,
    ) -> Option<shader::Action<Message>> {
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            state.elapsed = now.saturating_duration_since(state.start).as_secs_f32();
            Some(shader::Action::request_redraw_at(
                *now + Duration::from_millis(16),
            ))
        } else {
            None
        }
    }

    fn draw(&self, state: &Self::State, _: mouse::Cursor, _: Rectangle) -> FlowPrimitive {
        FlowPrimitive {
            map: self.0.clone(),
            color: crate::ui::theme::controller_flow().into_linear(),
            phase: (state.elapsed / 9.0).fract(),
            breath: 0.78 + 0.22 * (state.elapsed * std::f32::consts::TAU / 4.0).sin(),
        }
    }
}

#[derive(Debug)]
struct FlowPrimitive {
    map: Arc<FlowMap>,
    color: [f32; 4],
    phase: f32,
    breath: f32,
}

struct FlowPipeline {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    uniform: wgpu::Buffer,
    loaded: Option<(Arc<FlowMap>, wgpu::BindGroup)>,
}

impl shader::Pipeline for FlowPipeline {
    fn new(device: &wgpu::Device, _: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("手柄流光"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("轮廓弧长流光"),
            source: wgpu::ShaderSource::Wgsl(r#"
struct Parameters { color: vec4<f32>, animation: vec4<f32> }
@group(0) @binding(0) var field: texture_2d<f32>;
@group(0) @binding(1) var<uniform> parameters: Parameters;
struct Vertex { @builtin(position) position: vec4<f32>, @location(0) uv: vec2<f32> }
@vertex fn vs(@builtin(vertex_index) index: u32) -> Vertex {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return Vertex(vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), uv);
}
@fragment fn fs(vertex: Vertex) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(field));
    let position = vertex.uv * vec2<f32>(size) - 0.5;
    let base = vec2<i32>(floor(position));
    let fraction = fract(position);
    let a = textureLoad(field, clamp(base, vec2<i32>(0), size - 1), 0);
    let b = textureLoad(field, clamp(base + vec2<i32>(1, 0), vec2<i32>(0), size - 1), 0);
    let c = textureLoad(field, clamp(base + vec2<i32>(0, 1), vec2<i32>(0), size - 1), 0);
    let d = textureLoad(field, clamp(base + vec2<i32>(1, 1), vec2<i32>(0), size - 1), 0);
    let sample = mix(mix(a, b, fraction.x), mix(c, d, fraction.x), fraction.y);
    let coherence = min(dot(sample.xy, sample.xy), 1.0);
    if sample.z == 0.0 || coherence < 0.000001 {
        return vec4<f32>(0.0);
    }
    let progress = atan2(sample.y, sample.x) / 6.28318530718;
    let distance = abs(fract(progress - parameters.animation.x + 0.5) - 0.5);
    let beam = max(0.0, 1.0 - distance / 0.1);
    let alpha = min(sample.z * 2.4, 1.0) * beam * beam * (3.0 - 2.0 * beam) * parameters.animation.y * coherence;
    return vec4<f32>(parameters.color.rgb * alpha, alpha);
}
"#.into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("手柄流光"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipeline,
            layout,
            uniform,
            loaded: None,
        }
    }
}

impl shader::Primitive for FlowPrimitive {
    type Pipeline = FlowPipeline;

    fn prepare(
        &self,
        pipeline: &mut FlowPipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _: &Rectangle,
        _: &shader::Viewport,
    ) {
        if pipeline
            .loaded
            .as_ref()
            .is_none_or(|(map, _)| !Arc::ptr_eq(map, &self.map))
        {
            let size = wgpu::Extent3d {
                width: self.map.width,
                height: self.map.height,
                depth_or_array_layers: 1,
            };
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("轮廓路程与光晕强度"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba32Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let bytes: Vec<u8> = self
                .map
                .pixels
                .iter()
                .flatten()
                .flat_map(|value| value.to_ne_bytes())
                .collect();
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &bytes,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.map.width * 16),
                    rows_per_image: Some(self.map.height),
                },
                size,
            );
            let view = texture.create_view(&Default::default());
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &pipeline.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: pipeline.uniform.as_entire_binding(),
                    },
                ],
            });
            pipeline.loaded = Some((self.map.clone(), bind));
        }
        let values = [
            self.color[0],
            self.color[1],
            self.color[2],
            self.color[3],
            self.phase,
            self.breath,
            0.0,
            0.0,
        ];
        let bytes: Vec<u8> = values.into_iter().flat_map(f32::to_ne_bytes).collect();
        queue.write_buffer(&pipeline.uniform, 0, &bytes);
    }

    fn draw(&self, pipeline: &FlowPipeline, pass: &mut wgpu::RenderPass<'_>) -> bool {
        pass.set_pipeline(&pipeline.pipeline);
        pass.set_bind_group(0, &pipeline.loaded.as_ref().unwrap().1, &[]);
        pass.draw(0..3, 0..1);
        true
    }
}

fn render_outer_glow(linework: &tiny_skia::Pixmap) -> (tiny_skia::Pixmap, Vec<f32>) {
    let width = linework.width() as usize;
    let height = linework.height() as usize;
    let mut pixmap = tiny_skia::Pixmap::new(linework.width(), linework.height())
        .expect("手柄显示纹理尺寸必须有效");
    let mut mask: Vec<u8> = linework
        .pixels()
        .iter()
        .map(|pixel| u8::from(pixel.alpha() > 0))
        .collect();
    let mut scratch_mask = vec![0; width * height];

    // 闭运算弥合线稿中抗锯齿或端点造成的微小断口，再从外部泛洪，得到实体剪影。
    for dilate in [true, false] {
        for y in 0..height {
            for x in 0..width {
                let range = x.saturating_sub(2)..=(x + 2).min(width - 1);
                scratch_mask[y * width + x] = u8::from(if dilate {
                    range.into_iter().any(|xx| mask[y * width + xx] != 0)
                } else {
                    range.into_iter().all(|xx| mask[y * width + xx] != 0)
                });
            }
        }
        for y in 0..height {
            for x in 0..width {
                let range = y.saturating_sub(2)..=(y + 2).min(height - 1);
                mask[y * width + x] = u8::from(if dilate {
                    range
                        .into_iter()
                        .any(|yy| scratch_mask[yy * width + x] != 0)
                } else {
                    range
                        .into_iter()
                        .all(|yy| scratch_mask[yy * width + x] != 0)
                });
            }
        }
    }
    let mut outside = vec![false; width * height];
    let mut queue = std::collections::VecDeque::new();
    outside[0] = true;
    queue.push_back(0);
    while let Some(index) = queue.pop_front() {
        let x = index % width;
        let y = index / width;
        for next in [
            (x > 0).then(|| index - 1),
            (x + 1 < width).then(|| index + 1),
            (y > 0).then(|| index - width),
            (y + 1 < height).then(|| index + width),
        ]
        .into_iter()
        .flatten()
        {
            if !outside[next] && mask[next] == 0 {
                outside[next] = true;
                queue.push_back(next);
            }
        }
    }

    // 三次盒式模糊近似高斯衰减，滑动窗口避免缩放时按半径逐像素采样。
    let mut blurred: Vec<f32> = outside
        .iter()
        .map(|&outside| if outside { 0.0 } else { 255.0 })
        .collect();
    let mut scratch = vec![0.0; width * height];
    for radius in [26, 27, 27] {
        for y in 0..height {
            let row = y * width;
            let mut sum: f32 = blurred[row..row + (radius + 1).min(width)].iter().sum();
            for x in 0..width {
                scratch[row + x] = sum / (2 * radius + 1) as f32;
                if x >= radius {
                    sum -= blurred[row + x - radius];
                }
                if x + radius + 1 < width {
                    sum += blurred[row + x + radius + 1];
                }
            }
        }
        for x in 0..width {
            let mut sum: f32 = (0..(radius + 1).min(height))
                .map(|y| scratch[y * width + x])
                .sum();
            for y in 0..height {
                blurred[y * width + x] = sum / (2 * radius + 1) as f32;
                if y >= radius {
                    sum -= scratch[(y - radius) * width + x];
                }
                if y + radius + 1 < height {
                    sum += scratch[(y + radius + 1) * width + x];
                }
            }
        }
    }
    let [red, green, blue, _] = crate::ui::theme::controller_glow().into_rgba8();
    for (index, value) in blurred.iter().copied().enumerate() {
        let alpha = if outside[index] {
            (value.max(0.0) * 0.65).round() as u8
        } else {
            0
        };
        let pixel = &mut pixmap.data_mut()[index * 4..index * 4 + 4];
        pixel.copy_from_slice(&[
            ((red as u16 * alpha as u16 + 127) / 255) as u8,
            ((green as u16 * alpha as u16 + 127) / 255) as u8,
            ((blue as u16 * alpha as u16 + 127) / 255) as u8,
            alpha,
        ]);
    }
    (pixmap, blurred)
}

fn render_fixed_strokes(
    group: &usvg::Group,
    transform: tiny_skia::Transform,
    pixmap: &mut tiny_skia::Pixmap,
) {
    let [red, green, blue, _] = crate::ui::theme::controller_foreground().into_rgba8();
    for node in group.children() {
        match node {
            usvg::Node::Group(group) => render_fixed_strokes(group, transform, pixmap),
            usvg::Node::Path(path) if path.is_visible() => {
                let transformed = path
                    .data()
                    .clone()
                    .transform(path.abs_transform())
                    .unwrap()
                    .transform(transform)
                    .unwrap();
                let mut paint = tiny_skia::Paint::default();
                if let Some(fill) = path.fill() {
                    paint.set_color_rgba8(red, green, blue, fill.opacity().to_u8());
                    let rule = match fill.rule() {
                        usvg::FillRule::NonZero => tiny_skia::FillRule::Winding,
                        usvg::FillRule::EvenOdd => tiny_skia::FillRule::EvenOdd,
                    };
                    pixmap.fill_path(
                        &transformed,
                        &paint,
                        rule,
                        tiny_skia::Transform::identity(),
                        None,
                    );
                }
                if let Some(stroke) = path.stroke() {
                    paint.set_color_rgba8(red, green, blue, stroke.opacity().to_u8());
                    let mut stroke = stroke.to_tiny_skia();
                    stroke.width = stroke.width.min(OUTLINE_WIDTH) * 2.0;
                    pixmap.stroke_path(
                        &transformed,
                        &paint,
                        &stroke,
                        tiny_skia::Transform::identity(),
                        None,
                    );
                }
            }
            _ => {}
        }
    }
}

fn collect_paths(node: &usvg::Node, paths: &mut Vec<tiny_skia::Path>) -> io::Result<()> {
    match node {
        usvg::Node::Path(path) => paths.push(
            path.data()
                .clone()
                .transform(path.abs_transform())
                .ok_or_else(|| io::Error::other(i18n!(err_ui_outline_transform)))?,
        ),
        usvg::Node::Group(group) => {
            for child in group.children() {
                collect_paths(child, paths)?;
            }
        }
        _ => return Err(io::Error::other(i18n!(err_ui_outline_vector))),
    }
    Ok(())
}

impl SvgShape {
    pub fn bounds(&self) -> Rectangle {
        self.bounds
    }

    pub fn display_bounds(&self, scale: f32) -> Rectangle {
        let padding = OUTLINE_PADDING / scale;
        let mut bounds = self.bounds.expand(padding);
        // 半区的中线裁剪保持不动，只在外侧扩展描边留白。
        match self.half {
            Some(HorizontalHalf::Left) => bounds.width -= padding,
            Some(HorizontalHalf::Right) => {
                bounds.x += padding;
                bounds.width -= padding;
            }
            None => {}
        }
        bounds
    }

    /// 选中时才生成高亮；局部视口避免为小按键分配整张手柄大小的纹理。
    pub fn handle(&self, scale: f32) -> iced::widget::svg::Handle {
        let mut cached = self.handle.lock().unwrap();
        let revision = crate::ui::theme::revision();
        if cached
            .as_ref()
            .is_none_or(|(previous, previous_revision, _)| {
                *previous != scale || *previous_revision != revision
            })
        {
            let bounds = self.display_bounds(scale);
            let [red, green, blue, _] = crate::ui::theme::blue().into_rgba8();
            let color = format!("#{red:02x}{green:02x}{blue:02x}");
            let mut svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}" viewBox="{} {} {} {}">"#,
                bounds.width, bounds.height, bounds.x, bounds.y, bounds.width, bounds.height
            );
            if self.half.is_some() {
                // 合成到整张底图时也必须保留半区裁剪，不能依赖 SVG 输出视口。
                write!(svg, r#"<defs><clipPath id="half"><rect x="{}" y="{}" width="{}" height="{}"/></clipPath></defs><g clip-path="url(#half)">"#, bounds.x, bounds.y, bounds.width, bounds.height).unwrap();
            }
            if let Some([a, b, c]) = self.sector {
                let extend =
                    1.0 + 2.0 * OUTLINE_PADDING / scale / self.bounds.width.min(self.bounds.height);
                let b = a + (b - a) * extend;
                let c = a + (c - a) * extend;
                write!(svg, r#"<defs><clipPath id="sector"><path d="M{} {}L{} {}L{} {}Z"/></clipPath></defs><g clip-path="url(#sector)">"#, a.x, a.y, b.x, b.y, c.x, c.y).unwrap();
            }
            for path in &self.paths {
                write!(svg, r#"<path fill="{color}" fill-opacity="0.13" fill-rule="evenodd" stroke="{color}" stroke-width="{}" d=""#, OUTLINE_WIDTH / scale).unwrap();
                for segment in path.segments() {
                    use tiny_skia::PathSegment::*;
                    match segment {
                        MoveTo(p) => write!(svg, "M{} {}", p.x, p.y),
                        LineTo(p) => write!(svg, "L{} {}", p.x, p.y),
                        QuadTo(a, b) => write!(svg, "Q{} {} {} {}", a.x, a.y, b.x, b.y),
                        CubicTo(a, b, c) => {
                            write!(svg, "C{} {} {} {} {} {}", a.x, a.y, b.x, b.y, c.x, c.y)
                        }
                        Close => write!(svg, "Z"),
                    }
                    .unwrap();
                }
                svg.push_str("\"/>");
            }
            if self.sector.is_some() {
                svg.push_str("</g>");
            }
            if self.half.is_some() {
                svg.push_str("</g>");
            }
            svg.push_str("</svg>");
            *cached = Some((
                scale,
                revision,
                iced::widget::svg::Handle::from_memory(svg.into_bytes()),
            ));
        }
        cached.as_ref().unwrap().2.clone()
    }

    pub fn contains(&self, point: Point) -> bool {
        if !self.bounds.contains(point)
            || point.x >= self.bounds.x + self.bounds.width
            || point.y >= self.bounds.y + self.bounds.height
        {
            return false;
        }
        let x = ((point.x - self.bounds.x) * 2.0) as u32;
        let y = ((point.y - self.bounds.y) * 2.0) as u32;
        x < self.mask.width()
            && y < self.mask.height()
            && self.mask.data()[(y * self.mask.width() + x) as usize] > 0
    }

    pub fn hit_area<'a, Message: Clone + 'a>(
        self: &Arc<Self>,
        viewport: Rectangle,
        size: Size,
        message: Message,
    ) -> Element<'a, Message> {
        Element::new(ShapeHit {
            shape: self.clone(),
            viewport,
            size,
            message,
        })
    }
}

struct ControllerImage {
    handle: image::Handle,
    size: Size,
    allocation: OnceLock<image::Allocation>,
}

impl<Message> Widget<Message, Theme, Renderer> for ControllerImage {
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
        layout: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
        // 切换选区会产生新纹理；完成上传并持有分配后才绘制，避免首帧空白。
        self.allocation.get_or_init(|| {
            image::Renderer::load_image(renderer, &self.handle).expect("手柄纹理必须可上传")
        });
        let bounds = layout.bounds();
        image::Renderer::draw_image(
            renderer,
            image::Image::new(self.handle.clone()).snap(true),
            bounds,
            bounds,
        );
    }
}

struct ShapeHit<Message> {
    shape: Arc<SvgShape>,
    viewport: Rectangle,
    size: Size,
    message: Message,
}

impl<Message> ShapeHit<Message> {
    fn contains(&self, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle) -> bool {
        cursor
            .position()
            .filter(|point| viewport.contains(*point))
            .and_then(|_| cursor.position_in(layout.bounds()))
            .is_some_and(|point| {
                self.shape.contains(Point::new(
                    self.viewport.x + point.x * self.viewport.width / self.size.width,
                    self.viewport.y + point.y * self.viewport.height / self.size.height,
                ))
            })
    }
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for ShapeHit<Message> {
    fn size(&self) -> Size<Length> {
        Size::new(self.size.width.into(), self.size.height.into())
    }
    fn layout(&mut self, _: &mut Tree, _: &Renderer, _: &layout::Limits) -> layout::Node {
        layout::Node::new(self.size)
    }
    fn draw(
        &self,
        _: &Tree,
        _: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        _: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
    }
    fn update(
        &mut self,
        _: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if matches!(
            event,
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
        ) && self.contains(layout, cursor, viewport)
        {
            shell.publish(self.message.clone());
            shell.capture_event();
        }
    }
    fn mouse_interaction(
        &self,
        _: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        _: &Renderer,
    ) -> mouse::Interaction {
        if self.contains(layout, cursor, viewport) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "需要GPU的轮廓流光与循环回归"]
    fn contour_flow_moves_continuously_on_the_gpu_and_repeats_without_a_seam() {
        use iced::advanced::{Renderer as _, renderer::Headless};

        let runtime = <iced::executor::Default as iced::executor::Executor>::new().unwrap();
        let mut renderer = runtime
            .block_on(<Renderer as Headless>::new(
                crate::ui::theme::FONT,
                crate::ui::theme::TEXT_SIZE.into(),
                Some("wgpu"),
            ))
            .unwrap();
        for device in crate::devices::gamepad::DEVICES {
            let geometry = SvgGeometry::from_svg(device.svg).unwrap();
            let generation_started = Instant::now();
            geometry.image(320.0, None);
            let generation_time = generation_started.elapsed();
            let map = geometry.glow.lock().unwrap().as_ref().unwrap().flow.clone();
            let size = Size::new(map.width as f32 / 2.0, map.height as f32 / 2.0);
            let bounds = Rectangle::with_size(size);
            let mut view: Element<'_, ()> = Shader::new(FlowProgram(map))
                .width(size.width)
                .height(size.height)
                .into();
            let mut tree = Tree::new(&view);
            let node =
                view.as_widget_mut()
                    .layout(&mut tree, &renderer, &layout::Limits::new(size, size));
            let mut first = Vec::new();
            let mut previous: Option<Point> = None;
            let mut frame_times = Vec::new();
            for frame in 0..=61 {
                let elapsed = if frame == 61 {
                    36.0
                } else {
                    frame as f32 * 9.0 / 60.0
                };
                tree.state.downcast_mut::<FlowAnimation>().elapsed = elapsed;
                let frame_started = Instant::now();
                renderer.reset(bounds);
                view.as_widget().draw(
                    &tree,
                    &mut renderer,
                    &Theme::Dark,
                    &renderer::Style {
                        text_color: iced::Color::WHITE,
                    },
                    Layout::new(&node),
                    mouse::Cursor::Unavailable,
                    &bounds,
                );
                let pixels = Headless::screenshot(
                    &mut renderer,
                    Size::new(size.width as u32, size.height as u32),
                    1.0,
                    iced::Color::BLACK,
                );
                if frame > 1 {
                    frame_times.push(frame_started.elapsed().as_secs_f64() * 1000.0);
                }
                let mut weight = 0.0;
                let mut center = Point::ORIGIN;
                for (index, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
                    let intensity = pixel[0] as f32 + pixel[1] as f32 + pixel[2] as f32;
                    weight += intensity;
                    center.x += intensity * (index % size.width as usize) as f32;
                    center.y += intensity * (index / size.width as usize) as f32;
                }
                assert!(weight > 100.0, "{} 的流光不能消失", device.id);
                center.x /= weight;
                center.y /= weight;
                if frame <= 60 {
                    if let Some(last) = previous {
                        let movement = center.distance(last);
                        assert!(
                            movement > 0.05 && movement < 40.0,
                            "{} 帧{frame}的亮区移动{movement}px，不能停顿或跳角",
                            device.id
                        );
                    }
                    previous = Some(center);
                }
                if frame == 0 {
                    first = pixels.clone();
                }
                if frame == 61 {
                    assert!(
                        first.iter().zip(&pixels).all(|(a, b)| a.abs_diff(*b) <= 1),
                        "流光与呼吸的完整周期必须无缝衔接"
                    );
                }
            }
            frame_times.sort_by(f64::total_cmp);
            eprintln!(
                "{} 路程图生成={:.2}ms，GPU绘制含回读中位={:.3}ms，P95={:.3}ms",
                device.id,
                generation_time.as_secs_f64() * 1000.0,
                frame_times[frame_times.len() / 2],
                frame_times[frame_times.len() * 95 / 100]
            );
        }
    }

    #[test]
    fn opposite_flow_phases_blend_softly_without_moving_boundary_progress() {
        let (columns, rows) = (33, 5);
        let mut phases = vec![[0.0; 2]; columns * rows];
        let mut fixed = vec![false; phases.len()];
        for (index, phase) in phases.iter_mut().enumerate() {
            let x = index % columns;
            *phase = if x < columns / 2 {
                [1.0, 0.0]
            } else {
                [-1.0, 0.0]
            };
            fixed[index] = x == 0 || x == columns - 1;
        }
        smooth_flow_phases(&mut phases, &fixed, columns);
        for row in phases.chunks_exact(columns) {
            assert_eq!(row[0], [1.0, 0.0]);
            assert_eq!(row[columns - 1], [-1.0, 0.0]);
            assert!(
                row[columns / 2][0].abs() < 0.2,
                "相反方向相遇时必须平滑减弱，不能强制单位化后突然翻转"
            );
            assert!(
                row.windows(2)
                    .all(|pair| (pair[0][0] - pair[1][0]).abs() < 0.35),
                "离散区域的硬相位分界必须变成连续过渡"
            );
        }
    }

    #[test]
    fn flow_progress_follows_concave_contour_distance_instead_of_center_angles() {
        let (width, height) = (220, 180);
        let mut field = vec![0.0; width * height];
        let mut glow = tiny_skia::Pixmap::new(width as u32, height as u32).unwrap();
        for y in 20..160 {
            for x in 20..200 {
                if !(80..140).contains(&x) || y < 60 {
                    field[y * width + x] = 255.0;
                }
            }
        }
        for (pixel, value) in glow
            .data_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(&field)
        {
            pixel[3] = if *value == 0.0 { 80 } else { 0 };
        }
        let contour = glow_contour(&field, width, height);
        assert!(
            contour
                .iter()
                .any(|point| point.y > 100.0 && (point.x - 80.0).abs() < 2.0),
            "必须沿着凹边走，不能绕中心扫过凹口"
        );
        let perimeter: f32 = contour
            .iter()
            .zip(contour.iter().cycle().skip(1))
            .map(|(a, b)| a.distance(*b))
            .sum();
        let map = FlowMap::new(&field, &glow);
        let mut distance = 0.0;
        for (a, b) in contour.iter().zip(contour.iter().cycle().skip(1)) {
            assert!(a.distance(*b) < 1.5, "轮廓不能在角落或凹口跳跃");
            let pixel = map.pixels[a.y.round() as usize * width + a.x.round() as usize];
            let actual = pixel[1].atan2(pixel[0]) / std::f32::consts::TAU;
            let error = (actual - distance / perimeter + 0.5).rem_euclid(1.0) - 0.5;
            assert!(error.abs() < 2.0 / perimeter, "流光进度必须按真实路程分布");
            distance += a.distance(*b);
        }
        for (pixel, original) in map.pixels.iter().zip(glow.pixels()) {
            assert_eq!(
                pixel[2],
                original.alpha() as f32 / 255.0,
                "流光必须保留原光晕的外侧蒙版"
            );
        }
    }

    #[test]
    fn controller_glow_stays_outside_each_model_silhouette() {
        for device in crate::devices::gamepad::DEVICES {
            let geometry = SvgGeometry::from_svg(device.svg).unwrap();
            for width in [300.0, 600.0, 900.0] {
                let scale = width / geometry.bounds.width;
                let pixels = ((width + 2.0 * IMAGE_PADDING) * 2.0).ceil() as u32;
                let height =
                    ((geometry.bounds.height * scale + 2.0 * IMAGE_PADDING) * 2.0).ceil() as u32;
                let transform = tiny_skia::Transform::from_row(
                    scale * 2.0,
                    0.0,
                    0.0,
                    scale * 2.0,
                    (IMAGE_PADDING - geometry.bounds.x * scale) * 2.0,
                    (IMAGE_PADDING - geometry.bounds.y * scale) * 2.0,
                );
                let mut linework = tiny_skia::Pixmap::new(pixels, height).unwrap();
                render_fixed_strokes(geometry.tree.root(), transform, &mut linework);
                let (glow, _) = render_outer_glow(&linework);
                assert!(
                    glow.pixels().iter().any(|pixel| pixel.alpha() > 0),
                    "{} 应有外发光",
                    device.id
                );
                for (x, y) in [
                    (600.0, 250.0),
                    if device.is_xbox() {
                        (420.0, 90.0)
                    } else {
                        (380.0, 100.0)
                    },
                ] {
                    let x = ((IMAGE_PADDING + (x - geometry.bounds.x) * scale) * 2.0) as u32;
                    let y = ((IMAGE_PADDING + (y - geometry.bounds.y) * scale) * 2.0) as u32;
                    let index = (y * pixels + x) as usize;
                    assert_eq!(
                        glow.pixels()[index].alpha(),
                        0,
                        "{} 宽度{width} 在 ({x}, {y}) 内部发光",
                        device.id
                    );
                }
                if device.id == "dualsense_edge" {
                    for x in [489.0, 711.0] {
                        for (y, expected_inside) in [(475.0, true), (500.0, false)] {
                            let px =
                                ((IMAGE_PADDING + (x - geometry.bounds.x) * scale) * 2.0) as u32;
                            let py =
                                ((IMAGE_PADDING + (y - geometry.bounds.y) * scale) * 2.0) as u32;
                            let alpha = glow.pixels()[(py * pixels + px) as usize].alpha();
                            assert_eq!(
                                alpha == 0,
                                expected_inside,
                                "FN ({x}, {y}) 宽度{width} alpha={alpha}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn selected_strokes_share_base_pixels_and_selection_invalidates_the_image_cache() {
        let source = br#"<svg xmlns="http://www.w3.org/2000/svg" width="180" height="160"><g transform="translate(20.35 17.65) rotate(13)"><path id="first" d="M10.125 10.375L90.875 70.625" fill="none" stroke="black" stroke-width="3"/></g><path id="second" d="M30.25 125.75H140.5" fill="none" stroke="black" stroke-width="3"/></svg>"#;
        let geometry = SvgGeometry::from_svg(source).unwrap();
        let first = geometry
            .shape(&["first".into()], None, None)
            .unwrap()
            .unwrap();
        let second = geometry
            .shape(&["second".into()], None, None)
            .unwrap()
            .unwrap();
        for width in [157.25, 313.6, 533.25, 799.75] {
            let base = geometry.image(width, None);
            let selected = geometry.image(width, Some(&first));
            assert_eq!(selected.id(), geometry.image(width, Some(&first)).id());
            let (
                iced::advanced::image::Handle::Rgba {
                    pixels: original, ..
                },
                iced::advanced::image::Handle::Rgba { pixels, .. },
            ) = (&base, &selected)
            else {
                panic!("预期RGBA")
            };
            assert_eq!(original.len(), pixels.len());
            let mut highlighted = false;
            for (before, after) in original
                .as_chunks::<4>()
                .0
                .iter()
                .zip(pixels.as_chunks::<4>().0)
            {
                if before[3] == 0 {
                    assert!(after[3] <= 1, "宽度{width}时高亮不能偏离原描边");
                }
                highlighted |= *after == crate::ui::theme::blue().into_rgba8();
            }
            assert!(highlighted, "必须使用主题强调色绘制高亮");
            assert_ne!(selected.id(), geometry.image(width, Some(&second)).id());
            let restored = geometry.image(width, None);
            assert_ne!(selected.id(), restored.id());
            let iced::advanced::image::Handle::Rgba {
                pixels: restored, ..
            } = restored
            else {
                panic!("预期RGBA")
            };
            assert_eq!(original, &restored, "取消选择后恢复原底图");
        }
    }

    #[test]
    fn outline_width_stays_in_logical_pixels_when_the_controller_scales() {
        let source = br#"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="120"><g transform="translate(10 10)"><path id="outline" d="M10 10H90V90H10Z" fill="none" stroke="black" stroke-width="3"/><path d="M20 50H80" fill="none" stroke="black" stroke-width="1.25"/></g></svg>"#;
        let geometry = SvgGeometry::from_svg(source).unwrap();
        let shape = geometry
            .shape(&["outline".into()], None, None)
            .unwrap()
            .unwrap();
        for width in [100.0, 200.0, 500.0, 800.0] {
            let scale = width / geometry.bounds.width;
            let pixels_width = ((width + 2.0 * IMAGE_PADDING) * 2.0).ceil() as u32;
            let height =
                ((geometry.bounds.height * scale + 2.0 * IMAGE_PADDING) * 2.0).ceil() as u32;
            let mut linework = tiny_skia::Pixmap::new(pixels_width, height).unwrap();
            render_fixed_strokes(
                geometry.tree.root(),
                tiny_skia::Transform::from_row(
                    scale * 2.0,
                    0.0,
                    0.0,
                    scale * 2.0,
                    (IMAGE_PADDING - geometry.bounds.x * scale) * 2.0,
                    (IMAGE_PADDING - geometry.bounds.y * scale) * 2.0,
                ),
                &mut linework,
            );
            let pixels = linework.data();
            let x = ((IMAGE_PADDING + (60.0 - geometry.bounds.x) * scale) * 2.0) as u32;
            for (source_y, expected) in [(20.0, 2.0), (60.0, 1.25)] {
                let center =
                    ((IMAGE_PADDING + (source_y - geometry.bounds.y) * scale) * 2.0) as i32;
                let coverage: f32 = (center - 8..=center + 8)
                    .filter(|&y| y >= 0 && y < height as i32)
                    .map(|y| {
                        pixels[((y as u32 * pixels_width + x) * 4 + 3) as usize] as f32
                            / 255.0
                            / 2.0
                    })
                    .sum();
                assert!(
                    (coverage - expected).abs() < 0.05,
                    "显示宽度{width}时描边应为{expected}px，实际{coverage}px"
                );
            }
            let handle = shape.handle(scale);
            let iced::advanced::svg::Data::Bytes(bytes) = handle.data() else {
                panic!("高亮必须来自内存")
            };
            let tree = usvg::Tree::from_data(bytes, &usvg::Options::default()).unwrap();
            let mut node = &tree.root().children()[0];
            while let usvg::Node::Group(group) = node {
                node = &group.children()[0];
            }
            let usvg::Node::Path(path) = node else {
                panic!("预期高亮路径")
            };
            assert!((path.stroke().unwrap().width().get() * scale - 2.0).abs() < 0.0001);
        }
    }

    #[test]
    fn dualsense_face_symbols_keep_two_pixel_strokes_at_different_sizes() {
        for device in crate::devices::gamepad::DEVICES
            .iter()
            .filter(|device| !device.is_xbox())
        {
            let geometry = SvgGeometry::from_svg(device.svg).unwrap();
            for width in [300.0, 600.0, 900.0] {
                let image = geometry.image(width, None);
                let iced::advanced::image::Handle::Rgba {
                    width: pixels_width,
                    pixels,
                    ..
                } = image
                else {
                    panic!("预期RGBA")
                };
                let scale = width / geometry.bounds.width;
                for (x, y, horizontal) in [
                    (817.28, 246.774, false),
                    (766.158, 279.684, false),
                    (881.806, 290.538, true),
                ] {
                    let x = ((IMAGE_PADDING + (x - geometry.bounds.x) * scale) * 2.0) as i32;
                    let y = ((IMAGE_PADDING + (y - geometry.bounds.y) * scale) * 2.0) as i32;
                    let coverage: f32 = (-4..=4)
                        .map(|offset| {
                            let (x, y) = if horizontal {
                                (x + offset, y)
                            } else {
                                (x, y + offset)
                            };
                            pixels[((y as u32 * pixels_width + x as u32) * 4 + 3) as usize] as f32
                                / 255.0
                                / 2.0
                        })
                        .sum();
                    assert!(
                        (coverage - 2.0).abs() < 0.1,
                        "{} 显示宽度{width}时符号描边应为2px，实际{coverage}px",
                        device.id
                    );
                }
            }
        }
    }

    #[test]
    fn touchpad_regions_follow_their_curved_tops_without_changing_the_display() {
        for device in crate::devices::gamepad::DEVICES
            .iter()
            .filter(|device| !device.is_xbox())
        {
            let (outside_y, top_inside_y) = if device.id == "dualsense_edge" {
                (170.0, 180.0)
            } else {
                (155.0, 164.0)
            };
            let geometry = SvgGeometry::from_svg(device.svg).unwrap();
            let original: String = std::str::from_utf8(device.svg)
                .unwrap()
                .lines()
                .filter(|line| !line.contains("id=\"touchpad_region\""))
                .map(|line| format!("{line}\n"))
                .collect();
            let original = SvgGeometry::from_svg(original.as_bytes()).unwrap();
            assert_eq!(geometry.bounds, original.bounds);
            let image = geometry.image(600.0, None);
            let original_image = original.image(600.0, None);
            let (
                iced::advanced::image::Handle::Rgba { pixels, .. },
                iced::advanced::image::Handle::Rgba {
                    pixels: original_pixels,
                    ..
                },
            ) = (image, original_image)
            else {
                panic!("预期RGBA")
            };
            assert_eq!(pixels, original_pixels, "分区轮廓不能改变手柄底图");
            for (half, x, other_x) in [
                (HorizontalHalf::Left, 550.0, 650.0),
                (HorizontalHalf::Right, 650.0, 550.0),
            ] {
                let shape = geometry
                    .shape(&["touchpad_region".into()], Some(half), None)
                    .unwrap()
                    .unwrap();
                assert!(shape.contains(Point::new(x, 200.0)));
                assert!(
                    shape.contains(Point::new(x, top_inside_y)),
                    "上缘曲线内不能漏掉填充"
                );
                assert!(
                    !shape.contains(Point::new(x, outside_y)),
                    "上缘外的横条不能属于触摸板"
                );
                assert!(
                    !shape.contains(Point::new(other_x, 200.0)),
                    "不能跨过左右分区中线"
                );
                for width in [317.25, 633.5] {
                    let base = geometry.image(width, None);
                    let selected = geometry.image(width, Some(&shape));
                    let (
                        image::Handle::Rgba {
                            pixels: original, ..
                        },
                        image::Handle::Rgba {
                            width: pixels_width,
                            pixels,
                            ..
                        },
                    ) = (&base, &selected)
                    else {
                        panic!("预期RGBA")
                    };
                    let scale = width / geometry.bounds.width;
                    for (source_x, highlighted) in [(x, true), (other_x, false)] {
                        let px =
                            ((IMAGE_PADDING + (source_x - geometry.bounds.x) * scale) * 2.0) as u32;
                        let py =
                            ((IMAGE_PADDING + (200.0 - geometry.bounds.y) * scale) * 2.0) as u32;
                        let index = ((py * pixels_width + px) * 4) as usize;
                        let color = &pixels[index..index + 4];
                        if highlighted {
                            assert!(
                                color[3] > 0 && color != &original[index..index + 4],
                                "所选半区必须有高亮填充"
                            );
                        } else {
                            assert_eq!(
                                color,
                                &original[index..index + 4],
                                "合成纹理不能高亮另一半触摸板"
                            );
                        }
                    }
                }
                for scale in [0.25, 0.5, 1.0, 2.0] {
                    let handle = shape.handle(scale);
                    let iced::advanced::svg::Data::Bytes(bytes) = handle.data() else {
                        panic!("预期SVG")
                    };
                    let tree = usvg::Tree::from_data(bytes, &usvg::Options::default()).unwrap();
                    let bounds = shape.display_bounds(scale);
                    let mut pixmap = tiny_skia::Pixmap::new(
                        tree.size().width().ceil() as u32,
                        tree.size().height().ceil() as u32,
                    )
                    .unwrap();
                    resvg::render(
                        &tree,
                        tiny_skia::Transform::identity(),
                        &mut pixmap.as_mut(),
                    );
                    let inside = pixmap
                        .pixel((x - bounds.x) as u32, (200.0 - bounds.y) as u32)
                        .unwrap();
                    assert!(inside.alpha() > 0);
                    if bounds.contains(Point::new(x, outside_y)) {
                        assert_eq!(
                            pixmap
                                .pixel((x - bounds.x) as u32, (outside_y - bounds.y) as u32)
                                .unwrap()
                                .alpha(),
                            0,
                            "上缘外不能出现高亮填充"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn visible_bounds_follow_svg_transforms() {
        let source = br#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="200"><g transform="translate(20 30)"><path d="M0 0H100V100H70V40H30V100H0Z"/></g></svg>"#;
        let geometry = SvgGeometry::from_svg(source).unwrap();
        assert_eq!(
            geometry.bounds,
            Rectangle::new(Point::new(20.0, 30.0), Size::new(100.0, 100.0))
        );
        assert!(geometry.image.lock().unwrap().is_none());
        let image = geometry.image(100.0, None);
        assert_eq!(image.id(), geometry.image(100.0, None).id());
        let iced::advanced::image::Handle::Rgba {
            width,
            height,
            pixels,
            ..
        } = &image
        else {
            panic!("手柄纹理必须使用已解码 RGBA");
        };
        let padding = (IMAGE_PADDING * 2.0) as u32;
        assert_eq!((*width, *height), (200 + 2 * padding, 200 + 2 * padding));
        let filled = (((padding + 26) * width + padding + 26) * 4) as usize;
        assert_eq!(
            &pixels[filled..filled + 4],
            &crate::ui::theme::controller_foreground().into_rgba8()
        );
        assert!(pixels[(((padding + 160) * width + padding + 100) * 4 + 3) as usize] > 0);
        assert_ne!(image.id(), geometry.image(200.0, None).id());
        assert_ne!(
            image.id(),
            geometry.image(100.0, None).id(),
            "不保留历史分辨率纹理"
        );
        assert!(
            SvgGeometry::from_svg(
                br#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"/>"#
            )
            .is_err()
        );
    }

    #[test]
    fn shape_hit_testing_respects_transforms_cutouts_and_holes() {
        let source = br#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="200"><g transform="translate(20 30)"><path id="button" fill-rule="evenodd" d="M0 0H100V100H70V40H30V100H0Z M10 10H20V20H10Z"/></g></svg>"#;
        let geometry = SvgGeometry::from_svg(source).unwrap();
        let shape = geometry
            .shape(&["button".into()], None, None)
            .unwrap()
            .unwrap();
        assert!(shape.contains(Point::new(25.0, 35.0)));
        assert!(geometry.bounds.contains(Point::new(70.0, 110.0)));
        assert!(
            !shape.contains(Point::new(70.0, 110.0)),
            "不能用包围盒覆盖按钮缺口"
        );
        assert!(
            !shape.contains(Point::new(35.0, 45.0)),
            "孔洞不属于按钮内部"
        );
        assert!(
            !shape.contains(Point::new(5.0, 5.0)),
            "命中必须应用 SVG 变换"
        );
        assert!(
            shape.handle.lock().unwrap().is_none(),
            "未选中的形状不生成高亮 SVG"
        );
        let handle = shape.handle(1.0);
        assert_eq!(handle.id(), shape.handle(1.0).id(), "重复选中复用高亮");
        let iced::advanced::svg::Data::Bytes(bytes) = handle.data() else {
            panic!("内置高亮必须来自内存");
        };
        let highlight = usvg::Tree::from_data(bytes, &usvg::Options::default()).unwrap();
        assert_eq!(highlight.size().width(), shape.display_bounds(1.0).width);
        assert_eq!(highlight.size().height(), shape.display_bounds(1.0).height);
        let mut pixmap = tiny_skia::Pixmap::new(112, 112).unwrap();
        resvg::render(
            &highlight,
            tiny_skia::Transform::identity(),
            &mut pixmap.as_mut(),
        );
        assert!(pixmap.pixel(11, 11).unwrap().alpha() > 0);
        assert_eq!(pixmap.pixel(21, 21).unwrap().alpha(), 0);
        assert!(geometry.shape(&["missing".into()], None, None).is_err());
        assert!(geometry.shape(&[], None, None).unwrap().is_none());
    }

    #[test]
    fn horizontal_halves_clip_highlights_and_hits_at_the_transformed_shape_middle() {
        let source = br#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="200"><g transform="translate(20.25 30)"><path id="pad" fill-rule="evenodd" d="M0 0H100V100H70V40H30V100H0Z M10 10H20V20H10Z"/></g></svg>"#;
        let geometry = SvgGeometry::from_svg(source).unwrap();
        let left = geometry
            .shape(&["pad".into()], Some(HorizontalHalf::Left), None)
            .unwrap()
            .unwrap();
        let right = geometry
            .shape(&["pad".into()], Some(HorizontalHalf::Right), None)
            .unwrap()
            .unwrap();
        assert_eq!(left.bounds().x + left.bounds().width, 70.25);
        assert_eq!(right.bounds().x, 70.25);
        for scale in [0.25, 1.0, 3.0] {
            let bounds = left.display_bounds(scale);
            assert_eq!(bounds.x + bounds.width, 70.25);
            assert_eq!(right.display_bounds(scale).x, 70.25);
        }
        assert!(!left.contains(Point::new(70.25, 35.0)));
        assert!(right.contains(Point::new(70.25, 35.0)));
        for (shape, inside, opposite) in [
            (&left, Point::new(25.0, 35.0), Point::new(115.0, 35.0)),
            (&right, Point::new(115.0, 35.0), Point::new(25.0, 35.0)),
        ] {
            assert!(shape.contains(inside));
            assert!(!shape.contains(opposite));
            assert!(
                !shape.contains(Point::new(70.0, 110.0)),
                "裁剪仍保留原轮廓缺口"
            );
            let handle = shape.handle(1.0);
            let iced::advanced::svg::Data::Bytes(bytes) = handle.data() else {
                panic!("内置高亮必须来自内存");
            };
            let highlight = usvg::Tree::from_data(bytes, &usvg::Options::default()).unwrap();
            assert_eq!(highlight.size().width(), shape.display_bounds(1.0).width);
            let mut pixmap = tiny_skia::Pixmap::new(
                highlight.size().width().ceil() as u32,
                highlight.size().height().ceil() as u32,
            )
            .unwrap();
            resvg::render(
                &highlight,
                tiny_skia::Transform::identity(),
                &mut pixmap.as_mut(),
            );
            let x = (inside.x - shape.display_bounds(1.0).x) as u32;
            let y = (inside.y - shape.display_bounds(1.0).y) as u32;
            assert!(pixmap.pixel(x, y).unwrap().alpha() > 0);
        }
        assert!(!left.contains(Point::new(35.0, 45.0)), "半区命中仍排除孔洞");
    }

    #[test]
    fn dpad_sectors_share_the_circle_without_selecting_other_directions() {
        let source = br#"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="120"><circle id="dpad" cx="60" cy="60" r="50"/></svg>"#;
        let geometry = SvgGeometry::from_svg(source).unwrap();
        let directions = [
            (DpadSector::Up, Point::new(60.0, 25.0)),
            (DpadSector::Right, Point::new(95.0, 60.0)),
            (DpadSector::Down, Point::new(60.0, 95.0)),
            (DpadSector::Left, Point::new(25.0, 60.0)),
        ];
        for (index, (sector, inside)) in directions.iter().enumerate() {
            let shape = geometry
                .shape(&["dpad".into()], None, Some(*sector))
                .unwrap()
                .unwrap();
            let handle = shape.handle(1.0);
            let iced::advanced::svg::Data::Bytes(bytes) = handle.data() else {
                panic!("内置高亮必须来自内存");
            };
            let highlight = usvg::Tree::from_data(bytes, &usvg::Options::default()).unwrap();
            let mut pixmap = tiny_skia::Pixmap::new(112, 112).unwrap();
            resvg::render(
                &highlight,
                tiny_skia::Transform::identity(),
                &mut pixmap.as_mut(),
            );
            assert!(shape.contains(*inside));
            for (other, (_, point)) in directions.iter().enumerate() {
                let pixel = pixmap
                    .pixel(
                        (point.x - shape.display_bounds(1.0).x) as u32,
                        (point.y - shape.display_bounds(1.0).y) as u32,
                    )
                    .unwrap();
                assert_eq!(shape.contains(*point), index == other);
                assert_eq!(pixel.alpha() > 0, index == other);
            }
            assert!(!shape.contains(Point::new(10.0, 10.0)), "仍须排除圆外区域");
        }
    }
}
