//! SVG 流光的动画计时、软件合成与 GPU 绘制管线。

use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::Weak;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::Instant;

use resvg::tiny_skia;

use super::glow::FlowMap;
use super::glow::GLOW_INSET;
use super::glow::OUTER_BLUR_RADII;
use super::glow::OUTER_GLOW_OPACITY;
use super::glow::glow_falloff;
use super::glow::sample_falloff;
use super::texture::HighlightPatch;
use super::texture::IMAGE_PADDING;
use super::texture::SvgImage;
use crate::Element;
use crate::graphics::image::raster::TEXTURE_SCALE;
use crate::graphics::image::raster::raster_handle;
use crate::interaction::Clipboard;
use crate::interaction::Event;
use crate::interaction::Shell;
use crate::interaction::mouse;
use crate::layout::Length;
use crate::layout::Point;
use crate::layout::Rectangle;
use crate::layout::Size;
use crate::render::CoreRenderer as _;
use crate::render::Layout;
use crate::render::Renderer;
use crate::render::Widget;
use crate::render::color;
use crate::render::image;
use crate::render::image::Renderer as _;
use crate::render::layout;
use crate::render::renderer;
use crate::render::shader;
use crate::render::texture_pipeline;
use crate::render::upload_texture;
use crate::render::wgpu;
use crate::render::widget::Tree;
use crate::render::widget::tree;
use crate::runtime::window;
use crate::style::Color;
use crate::style::Theme;

// 流光计时、亮度与沿轮廓的长度；空间场精度参数集中在 glow.rs 文件头部。
/// 呼吸亮度的中心倍率，与振幅相加或相减得到峰谷亮度。
const BREATH_BASE: f32 = 0.78;
/// 呼吸亮度的正弦振幅；调大会加大明暗差异，需不大于中心倍率。
const BREATH_AMPLITUDE: f32 = 0.22;
/// 仅限制轮廓流光的更新频率，其他控件可独立请求重绘。
const FLOW_FRAME_INTERVAL: Duration = Duration::from_nanos(1_000_000_000_u64.div_ceil(45));
/// 流光的半长度，占整圈周长的比例；总长度为两倍该值，最大半长度为 0.5。
const FLOW_BEAM_HALF_WIDTH: f32 = 0.3;
/// 流光径向遮罩的亮度倍率；调大可增强流光，透明度最终限制在 0～1。
const FLOW_ALPHA_GAIN: f32 = 2.4;
/// 相位一致性低于此阈值时不绘制流光；用于屏蔽方向相消处的数值噪声。
const FLOW_COHERENCE_EPSILON: f32 = 0.000001;
const IMAGE_PADDING_PIXELS: f32 = IMAGE_PADDING * TEXTURE_SCALE;

pub(super) fn view<'a, Message: 'a>(
    image: SvgImage,
    size: Size,
    animation_status: Option<fn() -> AnimationStatus>,
) -> Element<'a, Message> {
    Element::new(FlowView {
        image,
        size,
        animation_status,
    })
}

struct FlowView {
    image: SvgImage,
    size: Size,
    animation_status: Option<fn() -> AnimationStatus>,
}

impl FlowView {
    fn animation(&self, state: &FlowAnimation) -> (f32, f32) {
        let style = self.image.style;
        let elapsed = state.elapsed.as_secs_f32();
        let phase = if style.flow_period.is_zero() || style.flow.a == 0.0 {
            0.0
        } else {
            (elapsed / style.flow_period.as_secs_f32()).fract()
        };
        let breath = if style.flow.a > 0.0 && !style.breath_period.is_zero() {
            BREATH_BASE
                + BREATH_AMPLITUDE
                    * (elapsed * std::f32::consts::TAU / style.breath_period.as_secs_f32()).sin()
        } else {
            1.0
        };
        (phase, breath)
    }
}

impl<Message> Widget<Message, Theme, Renderer> for FlowView {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<FlowAnimation>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(FlowAnimation::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.size.width.into(), self.size.height.into())
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, self.size.width, self.size.height)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        _: Layout<'_>,
        _: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        let style = self.image.style;
        if let Event::Window(window::Event::RedrawRequested(now)) = event
            && style.flow.a > 0.0
            && !(style.flow_period.is_zero() && style.breath_period.is_zero())
        {
            let status = self
                .animation_status
                .map_or_else(AnimationStatus::default, |read| read());
            let state = tree.state.downcast_mut::<FlowAnimation>();
            if let Some(next) = state.advance(*now, status) {
                shell.request_redraw_at(next);
            }
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        if let Some(renderer) = renderer.shader() {
            shader::Shader::<Message, _>::new(self)
                .draw(tree, renderer, theme, style, layout, cursor, viewport);
            return;
        }
        let bounds = layout.bounds();
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        let state = tree.state.downcast_ref::<FlowAnimation>();
        let mut cache = state.software_image.borrow_mut();
        let style = self.image.style;
        let colors = [style.background, style.outer_glow, style.flow];
        if cache.as_ref().is_none_or(|cached| {
            cached.source != self.image.base.id()
                || cached.size != self.size
                || cached.colors != colors
        }) {
            *cache = SoftwareImage::new(&self.image, self.size, colors);
        }
        if let Some(cached) = cache.as_mut() {
            let (phase, breath) = self.animation(state);
            let image = cached.render(self.image.highlight.as_ref(), phase, breath);
            let size = Size::new(cached.base.width() as f32, cached.base.height() as f32);
            let position = Point::new(bounds.x.round(), bounds.y.round());
            renderer.with_layer(clip, |renderer| {
                renderer.draw_image(
                    image::Image::new(image).filter_method(image::FilterMethod::Linear),
                    Rectangle::new(position, size),
                    clip,
                );
            });
        }
    }
}

// 软件渲染按显示像素缓存线稿与轮廓采样点。选区和动画变化都不重新缩放整张线稿。
struct SoftwareImage {
    source: image::Id,
    size: Size,
    colors: [Color; 3],
    transform: tiny_skia::Transform,
    base: tiny_skia::Pixmap,
    samples: Vec<GlowSample>,
    frame: Option<SoftwareFrame>,
}

struct SoftwareFrame {
    selection: Option<image::Id>,
    base: tiny_skia::Pixmap,
    highlight: Vec<(usize, [u8; 4])>,
    last: Option<((f32, f32), image::Handle)>,
}

struct GlowSample {
    index: usize,
    phase: f32,
    glow: f32,
    flow: f32,
}

impl SoftwareImage {
    fn new(image: &SvgImage, size: Size, colors: [Color; 3]) -> Option<Self> {
        let image::Handle::Rgba {
            width,
            height,
            pixels,
            ..
        } = &image.base
        else {
            return None;
        };
        let artwork = tiny_skia::PixmapRef::from_bytes(pixels, *width, *height)?;
        let mut base =
            tiny_skia::Pixmap::new(size.width.round() as u32, size.height.round() as u32)?;
        let map = &image.map;
        // 画布与线稿各自预留固定宽度的边距，对齐两者的实际轮廓。
        let canvas_scale = size.width / map.width as f32;
        let scale = canvas_scale * (map.width as f32 - 2.0 * IMAGE_PADDING_PIXELS)
            / (*width as f32 - 2.0 * IMAGE_PADDING_PIXELS);
        let offset = IMAGE_PADDING_PIXELS * (canvas_scale - scale);
        let transform = tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, offset, offset);
        let paint = tiny_skia::PixmapPaint {
            quality: tiny_skia::FilterQuality::Bilinear,
            ..Default::default()
        };
        base.draw_pixmap(0, 0, artwork, &paint, transform, None);
        let [background, outer, flow] = colors;
        let mut samples = Vec::new();
        if outer.a > 0.0 || flow.a > 0.0 {
            let falloff = glow_falloff(background, outer, OUTER_BLUR_RADII, OUTER_GLOW_OPACITY);
            let width = map.width as usize;
            let sample = |v: u32| ((v as f32 + 0.5) / canvas_scale) as usize;
            for y in 0..base.height() {
                let row = sample(y);
                if !(GLOW_INSET..map.height as usize - GLOW_INSET).contains(&row) {
                    continue;
                }
                for x in 0..base.width() {
                    let col = sample(x);
                    if !(GLOW_INSET..width - GLOW_INSET).contains(&col) {
                        continue;
                    }
                    let index = row * width + col;
                    // 和着色器一样，轮廓内让出一个逻辑像素，照亮抗锯齿边缘。
                    let [cos, sin, lookup] = map.sample(index);
                    if lookup == 0.0
                        || (map.inside(index)
                            && [index - GLOW_INSET * width, index + GLOW_INSET * width]
                                .into_iter()
                                .all(|row| {
                                    map.inside(row - GLOW_INSET) && map.inside(row + GLOW_INSET)
                                }))
                    {
                        continue;
                    }
                    let [glow, strength] = sample_falloff(&falloff, lookup);
                    // 连峰值都不足半级透明度的模糊尾部，量化成 RGBA 时始终为零。
                    let glow = glow * outer.a;
                    if glow + strength * FLOW_ALPHA_GAIN * flow.a < 0.5 / 255.0 {
                        continue;
                    }
                    let coherence = (cos * cos + sin * sin).min(1.0);
                    samples.push(GlowSample {
                        index: (y * base.width() + x) as usize,
                        phase: (sin.atan2(cos) / std::f32::consts::TAU).rem_euclid(1.0),
                        glow,
                        flow: (strength * FLOW_ALPHA_GAIN).min(1.0)
                            * flow.a
                            * coherence
                            * (1.0 - glow),
                    });
                }
            }
        }
        Some(Self {
            source: image.base.id(),
            size,
            colors,
            transform,
            base,
            samples,
            frame: None,
        })
    }

    fn render(&mut self, patch: Option<&HighlightPatch>, phase: f32, breath: f32) -> image::Handle {
        let selection = patch.map(|patch| patch.image.id());
        if self
            .frame
            .as_ref()
            .is_some_and(|frame| frame.selection != selection)
        {
            self.frame = None;
        }
        let frame = self.frame.get_or_insert_with(|| {
            SoftwareFrame::new(&self.base, self.transform, patch, selection)
        });
        if let Some(((angle, brightness), image)) = &frame.last
            && *angle == phase
            && *brightness == breath
        {
            return image.clone();
        }

        let mut output = frame.base.clone();
        let pixels = output.data_mut().as_chunks_mut::<4>().0;
        // 亮度只在选区内发光处变化，底色和描边直接复用。
        let weight = (breath * 256.0 + 0.5) as u16;
        for &(index, lit) in &frame.highlight {
            let pixel = &mut pixels[index];
            for (channel, light) in pixel.iter_mut().zip(lit) {
                *channel =
                    ((u16::from(*channel) * (256 - weight) + u16::from(light) * weight + 128) >> 8)
                        as u8;
            }
        }

        let [_, outer, flow] = self.colors;
        let mut outer = outer.into_rgba8();
        let mut flow = flow.into_rgba8();
        // 透明度已计入采样权重，预乘合成时第四通道取满值。
        outer[3] = 255;
        flow[3] = 255;
        for sample in &self.samples {
            let distance = (sample.phase - phase).abs();
            let beam = (1.0 - distance.min(1.0 - distance) / FLOW_BEAM_HALF_WIDTH).max(0.0);
            let light = sample.flow * beam * beam * (3.0 - 2.0 * beam) * breath;
            let pixel = &mut pixels[sample.index];
            let exposure = (255 - pixel[3]) as f32 / 255.0;
            for channel in 0..4 {
                let color = outer[channel] as f32 * sample.glow + flow[channel] as f32 * light;
                pixel[channel] = pixel[channel].saturating_add((color * exposure + 0.5) as u8);
            }
        }
        let image = raster_handle(output, None);
        frame.last = Some(((phase, breath), image.clone()));
        image
    }
}

impl SoftwareFrame {
    fn new(
        base: &tiny_skia::Pixmap,
        transform: tiny_skia::Transform,
        patch: Option<&HighlightPatch>,
        selection: Option<image::Id>,
    ) -> Self {
        let mut base = base.clone();
        let mut highlight = Vec::new();
        if let Some(patch) = patch {
            let draw = |output: &mut tiny_skia::Pixmap, image: &image::Handle| {
                let image::Handle::Rgba {
                    width,
                    height,
                    pixels,
                    ..
                } = image
                else {
                    return;
                };
                if let Some(source) = tiny_skia::PixmapRef::from_bytes(pixels, *width, *height) {
                    // 选区已包含局部底图，直接替换，避免叠加两次透明度。
                    let paint = tiny_skia::PixmapPaint {
                        blend_mode: tiny_skia::BlendMode::Source,
                        quality: tiny_skia::FilterQuality::Bilinear,
                        ..Default::default()
                    };
                    let [x, y] = patch.origin;
                    output.draw_pixmap(x as i32, y as i32, source, &paint, transform, None);
                }
            };
            draw(&mut base, &patch.unlit);
            if patch.unlit.id() != patch.image.id() {
                let mut lit = base.clone();
                draw(&mut lit, &patch.image);
                for (index, (dark, bright)) in base
                    .data()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(lit.data().as_chunks::<4>().0)
                    .enumerate()
                {
                    if dark != bright {
                        highlight.push((index, *bright));
                    }
                }
            }
        }
        Self {
            selection,
            base,
            highlight,
            last: None,
        }
    }
}

/// 宿主可在窗口进入后台或移动时暂停动画，交互式缩放时限制长帧的相位步进。
#[derive(Clone, Copy, Default)]
pub struct AnimationStatus {
    /// 暂停代数与当前是否暂停。即使期间没有重绘，恢复时也要更新代数。
    pub background: (u64, bool),
    /// 缩放代数与当前是否正在缩放。
    pub resizing: (u64, bool),
}

pub(super) struct FlowAnimation {
    last_frame: Instant,
    status: Option<AnimationStatus>,
    pub(super) elapsed: Duration,
    software_image: RefCell<Option<SoftwareImage>>,
}

impl Default for FlowAnimation {
    fn default() -> Self {
        Self {
            last_frame: Instant::now(),
            status: None,
            elapsed: Duration::ZERO,
            software_image: RefCell::default(),
        }
    }
}

impl FlowAnimation {
    fn advance(&mut self, now: Instant, status: AnimationStatus) -> Option<Instant> {
        let previous = self.status.replace(status).unwrap_or(status);
        if status.background.1 {
            return None;
        }
        let gap = now.saturating_duration_since(self.last_frame);
        self.elapsed += if previous.background.0 != status.background.0 {
            // 跨过暂停的首帧沿用上一帧的位置和亮度。
            Duration::ZERO
        } else if gap < FLOW_FRAME_INTERVAL {
            // 其他控件提前重绘时，沿用当前流光帧和原定的下次更新时间。
            return Some(self.last_frame + FLOW_FRAME_INTERVAL);
        } else if status.resizing.1 || previous.resizing.0 != status.resizing.0 {
            gap.min(FLOW_FRAME_INTERVAL * 2)
        } else {
            gap
        };
        self.last_frame = now;
        Some(now + FLOW_FRAME_INTERVAL)
    }
}

impl<Message> shader::Program<Message> for FlowView {
    type State = FlowAnimation;
    type Primitive = FlowPrimitive;

    fn draw(&self, state: &Self::State, _: mouse::Cursor, bounds: Rectangle) -> FlowPrimitive {
        let image = &self.image;
        let style = image.style;
        let (phase, breath) = self.animation(state);
        // 纹理高度向上取整，横纵都按完整画布宽度确定的纹理像素比例采样。
        let pixels_per_unit = image.map.width as f32 / self.size.width;
        FlowPrimitive {
            map: image.map.clone(),
            image: image.base.clone(),
            highlight: image.highlight.clone(),
            color: color::pack(style.flow).components(),
            falloff_colors: [style.background, style.outer_glow],
            phase,
            breath,
            visible_uv: [
                bounds.width / self.size.width,
                bounds.height * pixels_per_unit / image.map.height as f32,
            ],
            slot: AtomicUsize::new(0),
        }
    }
}

#[derive(Debug)]
struct FlowPrimitive {
    map: Arc<FlowMap>,
    image: image::Handle,
    highlight: Option<HighlightPatch>,
    color: [f32; 4],
    falloff_colors: [Color; 2],
    phase: f32,
    breath: f32,
    visible_uv: [f32; 2],
    slot: AtomicUsize,
}

struct FlowPipeline {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    // 缓存键只用于识别素材，不能让显存缓存延长 CPU 像素的寿命。
    fields: VecDeque<(Weak<FlowMap>, wgpu::TextureView)>,
    falloff: VecDeque<([Color; 2], wgpu::TextureView)>,
    image: VecDeque<(image::Id, wgpu::TextureView)>,
    highlights: VecDeque<(image::Id, [wgpu::TextureView; 2])>,
    empty_highlight: wgpu::TextureView,
    draws: Vec<DrawBinding>,
    next_draw: usize,
    sampler: wgpu::Sampler,
}

struct DrawBinding {
    uniform: wgpu::Buffer,
    textures: [wgpu::TextureView; 5],
    group: wgpu::BindGroup,
}

impl shader::Pipeline for FlowPipeline {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("SVG 流光"),
            entries: &[
                texture_entry(0, true),
                texture_entry(1, false),
                texture_entry(2, true),
                texture_entry(3, false),
                texture_entry(4, false),
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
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
            source: wgpu::ShaderSource::Wgsl((format!(
                "const FLOW_BEAM_HALF_WIDTH: f32 = {FLOW_BEAM_HALF_WIDTH};\nconst FLOW_ALPHA_GAIN: f32 = {FLOW_ALPHA_GAIN};\nconst FLOW_COHERENCE_EPSILON: f32 = {FLOW_COHERENCE_EPSILON};\nconst IMAGE_PADDING: f32 = {IMAGE_PADDING_PIXELS};\nconst INSET: i32 = {GLOW_INSET};\n"
            ) + r#"
struct Parameters { color: vec4<f32>, glow_color: vec4<f32>, animation: vec4<f32>, highlight: vec4<f32> }
@group(0) @binding(0) var field: texture_2d<f32>;
@group(0) @binding(1) var falloff: texture_2d<f32>;
@group(0) @binding(2) var artwork: texture_2d<f32>;
@group(0) @binding(3) var highlight: texture_2d<f32>;
@group(0) @binding(4) var unlit: texture_2d<f32>;
@group(0) @binding(5) var linear_sampler: sampler;
@group(0) @binding(6) var<uniform> parameters: Parameters;

fn artwork_pixel(point: vec2<i32>, origin: vec2<i32>, extent: vec2<i32>, size: vec2<i32>) -> vec4<f32> {
    let texel = clamp(point, vec2<i32>(0), size - 1);
    let local = texel - origin;
    if all(local >= vec2<i32>(0)) && all(local < extent) {
        return mix(textureLoad(unlit, local, 0), textureLoad(highlight, local, 0), parameters.animation.y);
    }
    return textureLoad(artwork, texel, 0);
}
fn artwork_color(uv: vec2<f32>) -> vec4<f32> {
    if parameters.highlight.z == 0.0 { return textureSampleLevel(artwork, linear_sampler, uv, 0.0); }
    let size = vec2<i32>(textureDimensions(artwork));
    let offset = vec2<i32>(parameters.highlight.xy);
    let extent = vec2<i32>(textureDimensions(highlight));
    let position = uv * vec2<f32>(size) - 0.5;
    let base = vec2<i32>(floor(position));
    if any(base + 1 < offset) || any(base >= offset + extent) {
        return textureSampleLevel(artwork, linear_sampler, uv, 0.0);
    }
    // 与完整预乘纹理一样，先取每个合成像素，再做线性插值。
    let p00 = artwork_pixel(base, offset, extent, size);
    let p10 = artwork_pixel(base + vec2<i32>(1, 0), offset, extent, size);
    let p01 = artwork_pixel(base + vec2<i32>(0, 1), offset, extent, size);
    let p11 = artwork_pixel(base + vec2<i32>(1, 1), offset, extent, size);
    let fraction = fract(position);
    return mix(mix(p00, p10, fraction.x), mix(p01, p11, fraction.x), fraction.y);
}
struct Vertex { @builtin(position) position: vec4<f32>, @location(0) uv: vec2<f32> }
@vertex fn vs(@builtin(vertex_index) index: u32) -> Vertex {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return Vertex(vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), uv);
}
@fragment fn fs(vertex: Vertex) -> @location(0) vec4<f32> {
    let screen_size = vec2<f32>(textureDimensions(field));
    let outline_size = vec2<f32>(textureDimensions(artwork));
    // 父布局截短留白时，纹理只取可见部分，SVG 仍使用完整画布的坐标。
    let uv = vertex.uv * parameters.animation.zw;
    let screen_uv = uv * screen_size;
    let ratio = (outline_size.x - 2.0 * IMAGE_PADDING) / (screen_size.x - 2.0 * IMAGE_PADDING);
    // 先对齐SVG 轮廓，再采样各自的留白；线稿换档不改变光效坐标。
    let outline_uv = ((screen_uv - IMAGE_PADDING) * ratio + IMAGE_PADDING) / outline_size;
    let foreground = artwork_color(outline_uv);
    let spatial = textureSampleLevel(field, linear_sampler, uv, 0.0);
    if foreground.a == 1.0 || spatial.b == 0.0 { return foreground; }
    var interior = spatial.a;
    if interior > 0.0 {
        // 双倍分辨率下退让一逻辑像素，让光覆盖描边外侧的抗锯齿边缘。
        interior = min(interior, min(
            min(textureSampleLevel(field, linear_sampler, uv, 0.0, vec2<i32>(-INSET, -INSET)).a,
                textureSampleLevel(field, linear_sampler, uv, 0.0, vec2<i32>( INSET, -INSET)).a),
            min(textureSampleLevel(field, linear_sampler, uv, 0.0, vec2<i32>(-INSET,  INSET)).a,
                textureSampleLevel(field, linear_sampler, uv, 0.0, vec2<i32>( INSET,  INSET)).a)));
    }
    let exposure = (1.0 - interior) * (1.0 - foreground.a);
    if exposure == 0.0 { return foreground; }
    let last = i32(textureDimensions(falloff).x) - 1;
    let lookup = spatial.b * f32(last);
    let lower = i32(lookup);
    let glow = mix(textureLoad(falloff, vec2<i32>(lower, 0), 0).xy, textureLoad(falloff, vec2<i32>(min(lower + 1, last), 0), 0).xy, fract(lookup));
    let glow_alpha = glow.x * parameters.glow_color.a;
    let sample = spatial.rg * (1023.0 / 511.0) - 1.0;
    let coherence = min(dot(sample, sample), 1.0);
    if coherence < FLOW_COHERENCE_EPSILON || parameters.color.a == 0.0 {
        return foreground + vec4<f32>(parameters.glow_color.rgb * glow_alpha, glow_alpha) * exposure;
    }
    let progress = atan2(sample.y, sample.x) / 6.28318530718;
    let distance = abs(fract(progress - parameters.animation.x + 0.5) - 0.5);
    let beam = max(0.0, 1.0 - distance / FLOW_BEAM_HALF_WIDTH);
    let alpha = min(glow.y * FLOW_ALPHA_GAIN, 1.0) * parameters.color.a * beam * beam * (3.0 - 2.0 * beam) * parameters.animation.y * coherence;
    let background = vec4<f32>(parameters.glow_color.rgb * glow_alpha + parameters.color.rgb * alpha * (1.0 - glow_alpha), glow_alpha + alpha * (1.0 - glow_alpha));
    return foreground + background * exposure;
}
"#).into()),
        });
        let pipeline =
            texture_pipeline(device, format, "SVG 流光", Some(&pipeline_layout), &shader);
        Self {
            pipeline,
            layout,
            fields: VecDeque::new(),
            falloff: VecDeque::new(),
            image: VecDeque::new(),
            highlights: VecDeque::new(),
            empty_highlight: upload_texture(
                device,
                queue,
                "透明高亮占位",
                [1, 1],
                wgpu::TextureFormat::Rgba8Unorm,
                &[0; 4],
            ),
            draws: Vec::new(),
            next_draw: 0,
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
        }
    }

    fn trim(&mut self) {
        // 同屏使用的图都要保留。离开手柄页后只留最后一份。
        let capacity = if self.next_draw == 0 {
            1
        } else {
            RESIDENT_VARIANTS.max(self.next_draw)
        };
        self.fields.truncate(capacity);
        self.falloff.truncate(capacity);
        self.image.truncate(capacity);
        self.highlights.truncate(capacity);
        self.draws.truncate(self.next_draw);
        self.next_draw = 0;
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
        if !promote(&mut pipeline.fields, |(map, _)| {
            map.as_ptr() == Arc::as_ptr(&self.map)
        }) {
            let view = upload_texture(
                device,
                queue,
                "轮廓相位、衰减坐标和剪影",
                [self.map.width, self.map.height],
                wgpu::TextureFormat::Rgb10a2Unorm,
                self.map.pixels.as_flattened(),
            );
            pipeline
                .fields
                .push_front((Arc::downgrade(&self.map), view));
        }

        let colors = self.falloff_colors;
        if !promote(&mut pipeline.falloff, |(cached, _)| *cached == colors) {
            let falloff = glow_falloff(colors[0], colors[1], OUTER_BLUR_RADII, OUTER_GLOW_OPACITY);
            let bytes: Vec<u8> = falloff
                .iter()
                .flatten()
                .flat_map(|value| value.to_le_bytes())
                .collect();
            let texture = upload_texture(
                device,
                queue,
                "光晕衰减表",
                [falloff.len() as u32, 1],
                wgpu::TextureFormat::Rg32Float,
                &bytes,
            );
            pipeline.falloff.push_front((colors, texture));
        }

        if !promote(&mut pipeline.image, |(id, _)| *id == self.image.id()) {
            let view = upload_image(device, queue, &self.image, "SVG 底图");
            pipeline.image.push_front((self.image.id(), view));
        }
        let [highlight, unlit] = if let Some(patch) = &self.highlight {
            // 有光与无光是同一个高亮的两张纹理，始终成对淘汰。
            let id = patch.image.id();
            if !promote(&mut pipeline.highlights, |(cached, _)| *cached == id) {
                let lit = upload_image(device, queue, &patch.image, "SVG 局部高亮");
                let unlit = if patch.unlit.id() == id {
                    lit.clone()
                } else {
                    upload_image(device, queue, &patch.unlit, "SVG 无光选区")
                };
                pipeline.highlights.push_front((id, [lit, unlit]));
            }
            pipeline.highlights[0].1.clone()
        } else {
            [
                pipeline.empty_highlight.clone(),
                pipeline.empty_highlight.clone(),
            ]
        };
        let textures = [
            &pipeline.fields[0].1,
            &pipeline.falloff[0].1,
            &pipeline.image[0].1,
            &highlight,
            &unlit,
        ];
        // Iced 会先准备整帧，再按各图元的视口绘制。
        let slot = pipeline.next_draw;
        pipeline.next_draw += 1;
        self.slot.store(slot, Ordering::Relaxed);
        if pipeline.draws.get(slot).is_none_or(|draw| {
            draw.textures
                .iter()
                .zip(textures)
                .any(|(before, now)| before != now)
        }) {
            let uniform = pipeline.draws.get(slot).map_or_else(
                || {
                    device.create_buffer(&wgpu::BufferDescriptor {
                        label: None,
                        size: 64,
                        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    })
                },
                |draw| draw.uniform.clone(),
            );
            let mut entries: Vec<_> = (0..)
                .zip(textures)
                .map(|(binding, view)| wgpu::BindGroupEntry {
                    binding,
                    resource: wgpu::BindingResource::TextureView(view),
                })
                .collect();
            entries.extend([
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&pipeline.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: uniform.as_entire_binding(),
                },
            ]);
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &pipeline.layout,
                entries: &entries,
            });
            let draw = DrawBinding {
                uniform,
                textures: textures.map(Clone::clone),
                group,
            };
            if slot == pipeline.draws.len() {
                pipeline.draws.push(draw);
            } else {
                pipeline.draws[slot] = draw;
            }
        }
        let glow_color = color::pack(colors[1]).components();
        let highlight = self.highlight.as_ref().map_or([0.0; 4], |patch| {
            [patch.origin[0] as f32, patch.origin[1] as f32, 1.0, 0.0]
        });
        let values = [
            self.color[0],
            self.color[1],
            self.color[2],
            self.color[3],
            glow_color[0],
            glow_color[1],
            glow_color[2],
            glow_color[3],
            self.phase,
            self.breath,
            self.visible_uv[0],
            self.visible_uv[1],
            highlight[0],
            highlight[1],
            highlight[2],
            highlight[3],
        ];
        let bytes = values.map(f32::to_le_bytes);
        queue.write_buffer(&pipeline.draws[slot].uniform, 0, bytes.as_flattened());
    }

    fn draw(&self, pipeline: &FlowPipeline, pass: &mut wgpu::RenderPass<'_>) -> bool {
        let bind = &pipeline.draws[self.slot.load(Ordering::Relaxed)].group;
        pass.set_pipeline(&pipeline.pipeline);
        pass.set_bind_group(0, bind, &[]);
        pass.draw(0..3, 0..1);
        true
    }
}

// 尺寸、配色和选区共用同一上限，最多保留当前和上一份。
pub(super) const RESIDENT_VARIANTS: usize = 2;

pub(super) fn promote<T>(cache: &mut VecDeque<T>, matches: impl FnMut(&T) -> bool) -> bool {
    let Some(index) = cache.iter().position(matches) else {
        return false;
    };
    if index > 0
        && let Some(entry) = cache.remove(index)
    {
        cache.push_front(entry);
    }
    true
}

fn upload_image(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    handle: &image::Handle,
    label: &str,
) -> wgpu::TextureView {
    let image::Handle::Rgba {
        width,
        height,
        pixels,
        ..
    } = handle
    else {
        unreachable!("SVG 纹理必须是已解码 RGBA");
    };
    upload_texture(
        device,
        queue,
        label,
        [*width, *height],
        wgpu::TextureFormat::Rgba8Unorm,
        pixels,
    )
}

fn texture_entry(binding: u32, filterable: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

#[cfg(test)]
#[path = "../../../tests/src/graphics/diagram/flow_test.rs"]
mod tests;
