//! SVG 流光的动画计时、GPU 纹理与绘制管线。

use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::Instant;

use resvg::tiny_skia;

use super::glow::FlowMap;
use super::glow::GlowMask;
use super::glow::OUTER_BLUR_RADII;
use super::glow::OUTER_GLOW_OPACITY;
use super::glow::glow_falloff;
use super::graphic::TEXTURE_SCALE;
use super::graphic::raster_handle;
use super::svg::IMAGE_PADDING;
use super::svg::SvgStyle;
use crate::Element;
use crate::interaction::Clipboard;
use crate::interaction::Event;
use crate::interaction::Shell;
use crate::interaction::mouse;
use crate::layout::Length;
use crate::layout::Rectangle;
use crate::layout::Size;
use crate::layout::Vector;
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
/// 动画请求下一帧的间隔，单位为毫秒；调大可降低刷新频率和持续绘制开销。
const REDRAW_INTERVAL_MS: u64 = 16;
/// 流光的半长度，占整圈周长的比例；总长度为两倍该值，最大半长度为 0.5。
const FLOW_BEAM_HALF_WIDTH: f32 = 0.3;
/// 流光径向遮罩的亮度倍率；调大可增强流光，透明度最终限制在 0～1。
const FLOW_ALPHA_GAIN: f32 = 2.4;
/// 相位一致性低于此阈值时不绘制流光；用于屏蔽方向相消处的数值噪声。
const FLOW_COHERENCE_EPSILON: f32 = 0.000001;
const IMAGE_PADDING_PIXELS: f32 = IMAGE_PADDING * TEXTURE_SCALE;

#[derive(Clone)]
pub(super) struct FlowProgram {
    pub(super) map: Arc<FlowMap>,
    pub(super) mask: Arc<GlowMask>,
    // GPU 需要先对预乘颜色插值，再与外发光合成。
    pub(super) image: image::Handle,
    pub(super) style: SvgStyle,
    pub(super) highlight: Option<HighlightPatch>,
    // 放置前没有画布尺寸；视图提供含留白的宽度作为等比采样基准。
    pub(super) full_width: Option<f32>,
    pub(super) animation_status: Option<fn() -> AnimationStatus>,
}

impl FlowProgram {
    pub(super) fn view<'a, Message: 'a>(self, size: Size) -> Element<'a, Message> {
        Element::new(FlowView {
            program: self,
            size,
        })
    }
}

struct FlowView {
    program: FlowProgram,
    size: Size,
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
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        if matches!(renderer, Renderer::Primary(_))
            && let Some(action) = shader::Program::<Message>::update(
                &self.program,
                tree.state.downcast_mut::<FlowAnimation>(),
                event,
                layout.bounds(),
                cursor,
            )
        {
            shell.request_redraw_at(action.into_inner().1);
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
        if matches!(renderer, Renderer::Primary(_)) {
            shader::Shader::<Message, _>::new(&self.program)
                .draw(tree, renderer, theme, style, layout, cursor, viewport);
            return;
        }
        let bounds = layout.bounds();
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        let FlowProgram {
            mask,
            image,
            highlight,
            ..
        } = &self.program;
        let state = tree.state.downcast_ref::<FlowAnimation>();
        let sources = (image.id(), highlight.as_ref().map(|patch| patch.image.id()));
        let mut cache = state.software_image.borrow_mut();
        if cache.as_ref().is_none_or(|image| image.sources != sources) {
            *cache = software_image(image, highlight.as_ref(), sources);
        }
        if let Some(cached) = cache.as_ref() {
            // 画布和底图按各自的纹理尺寸留白，缩放时按实际轮廓宽度对齐。
            let mask_width = mask.width as f32;
            let artwork_width = cached.size.width as f32;
            let canvas_scale = self.size.width / mask_width;
            let scale = canvas_scale * (mask_width - 2.0 * IMAGE_PADDING_PIXELS)
                / (artwork_width - 2.0 * IMAGE_PADDING_PIXELS);
            let offset = IMAGE_PADDING_PIXELS * (canvas_scale - scale);
            let destination = Rectangle::new(
                bounds.position() + Vector::new(offset, offset),
                Size::new(artwork_width * scale, cached.size.height as f32 * scale),
            );
            renderer.with_layer(clip, |renderer| {
                renderer.draw_image(
                    image::Image::new(cached.image.clone())
                        .filter_method(image::FilterMethod::Linear),
                    destination,
                    clip,
                );
            });
        }
    }
}

struct SoftwareImage {
    sources: (image::Id, Option<image::Id>),
    image: image::Handle,
    size: Size<u32>,
}

fn software_image(
    base: &image::Handle,
    highlight: Option<&HighlightPatch>,
    sources: (image::Id, Option<image::Id>),
) -> Option<SoftwareImage> {
    let image::Handle::Rgba {
        width,
        height,
        pixels,
        ..
    } = base
    else {
        return None;
    };
    let mut pixels = pixels.to_vec();
    if let Some(HighlightPatch {
        origin: [x, y],
        image:
            image::Handle::Rgba {
                width: patch_width,
                pixels: patch,
                ..
            },
        ..
    }) = highlight
    {
        // 高亮已与局部底图合成，替换对应像素以保留原有透明度。
        let row_bytes = *patch_width as usize * 4;
        for (row, patch) in patch.chunks_exact(row_bytes).enumerate() {
            let start = ((*y as usize + row) * *width as usize + *x as usize) * 4;
            pixels[start..start + row_bytes].copy_from_slice(patch);
        }
    }
    let size = tiny_skia::IntSize::from_wh(*width, *height)?;
    let pixmap = tiny_skia::Pixmap::from_vec(pixels, size)?;
    Some(SoftwareImage {
        sources,
        image: raster_handle(pixmap, None),
        size: Size::new(*width, *height),
    })
}

/// 宿主可按窗口可见性暂停动画，或在交互式缩放中限制长帧的相位步进。
#[derive(Clone, Copy, Default)]
pub struct AnimationStatus {
    /// 代数在每次后台状态实际切换时递增，即使期间没有收到重绘。
    pub background: (u64, bool),
    /// 代数在每次拖动状态实际切换时递增。
    pub resizing: (u64, bool),
}

#[derive(Clone, Debug)]
pub(super) struct HighlightPatch {
    pub(super) origin: [u32; 2],
    pub(super) image: image::Handle,
    pub(super) unlit: image::Handle,
}

pub(super) struct FlowAnimation {
    start: Instant,
    last_frame: Instant,
    status: Option<AnimationStatus>,
    pub(super) elapsed: f32,
    software_image: RefCell<Option<SoftwareImage>>,
}

impl Default for FlowAnimation {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            start: now,
            last_frame: now,
            status: None,
            elapsed: 0.0,
            software_image: RefCell::default(),
        }
    }
}

impl FlowAnimation {
    fn advance(&mut self, now: Instant, status: AnimationStatus) -> bool {
        let previous = self.status.replace(status).unwrap_or(status);
        if status.background.1 {
            return false;
        }
        if previous.background.0 != status.background.0 {
            self.start = now - Duration::from_secs_f32(self.elapsed);
        } else if status.resizing.1 || previous.resizing.0 != status.resizing.0 {
            // 拖窗循环偶尔延迟呈现。在拖动和松手后的第一帧吸收过长间隔。
            let gap = now.saturating_duration_since(self.last_frame);
            self.start += gap.saturating_sub(Duration::from_millis(2 * REDRAW_INTERVAL_MS));
        }
        self.elapsed = now.saturating_duration_since(self.start).as_secs_f32();
        self.last_frame = now;
        true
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
        if self.style.flow.a > 0.0
            && !(self.style.flow_period.is_zero() && self.style.breath_period.is_zero())
            && let Event::Window(window::Event::RedrawRequested(now)) = event
        {
            state
                .advance(
                    *now,
                    self.animation_status
                        .map_or_else(AnimationStatus::default, |read| read()),
                )
                .then(|| {
                    shader::Action::request_redraw_at(
                        *now + Duration::from_millis(REDRAW_INTERVAL_MS),
                    )
                })
        } else {
            None
        }
    }

    fn draw(&self, state: &Self::State, _: mouse::Cursor, bounds: Rectangle) -> FlowPrimitive {
        let style = self.style;
        FlowPrimitive {
            map: self.map.clone(),
            mask: self.mask.clone(),
            image: self.image.clone(),
            highlight: self.highlight.clone(),
            color: color::pack(style.flow).components(),
            falloff_colors: [style.background, style.outer_glow],
            phase: if style.flow_period.is_zero() {
                0.0
            } else {
                (state.elapsed / style.flow_period.as_secs_f32()).fract()
            },
            breath: if style.flow.a > 0.0 && !style.breath_period.is_zero() {
                BREATH_BASE
                    + BREATH_AMPLITUDE
                        * (state.elapsed * std::f32::consts::TAU
                            / style.breath_period.as_secs_f32())
                        .sin()
            } else {
                1.0
            },
            visible_uv: self.full_width.map_or([1.0; 2], |full_width| {
                // 纹理高度向上取整，横纵都按同一个纹理像素比例采样。
                let pixels_per_unit = self.mask.width as f32 / full_width;
                [
                    bounds.width / full_width,
                    bounds.height * pixels_per_unit / self.mask.height as f32,
                ]
            }),
            slot: AtomicUsize::new(0),
        }
    }
}

#[derive(Debug)]
pub(super) struct FlowPrimitive {
    map: Arc<FlowMap>,
    mask: Arc<GlowMask>,
    image: image::Handle,
    highlight: Option<HighlightPatch>,
    color: [f32; 4],
    falloff_colors: [Color; 2],
    phase: f32,
    breath: f32,
    visible_uv: [f32; 2],
    slot: AtomicUsize,
}

pub(super) struct FlowPipeline {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    phases: VecDeque<(Arc<FlowMap>, wgpu::TextureView)>,
    loaded: VecDeque<LoadedGlow>,
    falloff: VecDeque<([Color; 2], wgpu::TextureView)>,
    image: VecDeque<(image::Id, wgpu::TextureView)>,
    highlights: VecDeque<(image::Id, wgpu::TextureView)>,
    empty_highlight: wgpu::TextureView,
    draws: Vec<DrawBinding>,
    next_draw: usize,
    sampler: wgpu::Sampler,
    blur: GlowBlur,
}

struct DrawBinding {
    uniform: wgpu::Buffer,
    textures: [wgpu::TextureView; 7],
    group: wgpu::BindGroup,
}

struct LoadedGlow {
    mask: Arc<GlowMask>,
    mask_view: wgpu::TextureView,
    blurred: wgpu::TextureView,
}

impl shader::Pipeline for FlowPipeline {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("SVG 流光"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                texture_entry(2, true),
                texture_entry(3, false),
                texture_entry(4, false),
                texture_entry(5, true),
                texture_entry(7, false),
                texture_entry(8, false),
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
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
            source: wgpu::ShaderSource::Wgsl((format!(
                "const FLOW_BEAM_HALF_WIDTH: f32 = {FLOW_BEAM_HALF_WIDTH};\nconst FLOW_ALPHA_GAIN: f32 = {FLOW_ALPHA_GAIN};\nconst FLOW_COHERENCE_EPSILON: f32 = {FLOW_COHERENCE_EPSILON};\nconst IMAGE_PADDING: f32 = {IMAGE_PADDING_PIXELS};\n"
            ) + r#"
struct Parameters { color: vec4<f32>, glow_color: vec4<f32>, animation: vec4<f32>, highlight: vec4<f32> }
@group(0) @binding(0) var field: texture_2d<u32>;
@group(0) @binding(1) var<uniform> parameters: Parameters;
@group(0) @binding(2) var mask: texture_2d<f32>;
@group(0) @binding(3) var blurred: texture_2d<f32>;
@group(0) @binding(4) var falloff: texture_2d<f32>;
@group(0) @binding(5) var artwork: texture_2d<f32>;
@group(0) @binding(6) var linear_sampler: sampler;
@group(0) @binding(7) var highlight: texture_2d<f32>;
@group(0) @binding(8) var unlit: texture_2d<f32>;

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
fn phase_at(point: vec2<i32>, size: vec2<i32>) -> vec2<f32> {
    return unpack2x16snorm(textureLoad(field, clamp(point, vec2<i32>(0), size - 1), 0).x);
}
struct Vertex { @builtin(position) position: vec4<f32>, @location(0) uv: vec2<f32> }
@vertex fn vs(@builtin(vertex_index) index: u32) -> Vertex {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return Vertex(vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), uv);
}
@fragment fn fs(vertex: Vertex) -> @location(0) vec4<f32> {
    let screen_size = vec2<i32>(textureDimensions(mask));
    let outline_size = vec2<f32>(textureDimensions(artwork));
    // 父布局截短留白时，纹理只取可见部分，SVG 仍使用完整画布的坐标。
    let uv = vertex.uv * parameters.animation.zw;
    let screen_uv = uv * vec2<f32>(screen_size);
    let ratio = (outline_size.x - 2.0 * IMAGE_PADDING) / (f32(screen_size.x) - 2.0 * IMAGE_PADDING);
    // 先对齐SVG 轮廓，再采样各自的留白；线稿换档不改变光效坐标。
    let outline_uv = ((screen_uv - IMAGE_PADDING) * ratio + IMAGE_PADDING) / outline_size;
    let foreground = artwork_color(outline_uv);
    if foreground.a == 1.0 { return foreground; }
    var interior = textureSampleLevel(mask, linear_sampler, uv, 0.0).x;
    if interior > 0.0 {
        // 双倍分辨率下退让一逻辑像素，让光覆盖描边外侧的抗锯齿边缘。
        interior = min(interior, min(
            min(textureSampleLevel(mask, linear_sampler, uv, 0.0, vec2<i32>(-2, -2)).x,
                textureSampleLevel(mask, linear_sampler, uv, 0.0, vec2<i32>( 2, -2)).x),
            min(textureSampleLevel(mask, linear_sampler, uv, 0.0, vec2<i32>(-2,  2)).x,
                textureSampleLevel(mask, linear_sampler, uv, 0.0, vec2<i32>( 2,  2)).x)));
    }
    let exposure = (1.0 - interior) * (1.0 - foreground.a);
    if exposure == 0.0 { return foreground; }
    let screen_position = screen_uv - 0.5;
    let screen_base = vec2<i32>(floor(screen_position));
    let fraction_screen = fract(screen_position);
    let blur_a = textureLoad(blurred, clamp(screen_base, vec2<i32>(0), screen_size - 1), 0).x;
    let blur_b = textureLoad(blurred, clamp(screen_base + vec2<i32>(1, 0), vec2<i32>(0), screen_size - 1), 0).x;
    let blur_c = textureLoad(blurred, clamp(screen_base + vec2<i32>(0, 1), vec2<i32>(0), screen_size - 1), 0).x;
    let blur_d = textureLoad(blurred, clamp(screen_base + vec2<i32>(1, 1), vec2<i32>(0), screen_size - 1), 0).x;
    let value = clamp(mix(mix(blur_a, blur_b, fraction_screen.x), mix(blur_c, blur_d, fraction_screen.x), fraction_screen.y), 0.0, 1.0);
    let lookup = sqrt(value) * 255.0;
    let lower = i32(lookup);
    let glow = mix(textureLoad(falloff, vec2<i32>(lower, 0), 0).xy, textureLoad(falloff, vec2<i32>(min(lower + 1, 255), 0), 0).xy, fract(lookup));
    let glow_alpha = glow.x * parameters.glow_color.a;
    if glow_alpha == 0.0 && (glow.y == 0.0 || parameters.color.a == 0.0) { return foreground; }
    let size = vec2<i32>(textureDimensions(field));
    let a = phase_at(screen_base, size);
    let b = phase_at(screen_base + vec2<i32>(1, 0), size);
    let c = phase_at(screen_base + vec2<i32>(0, 1), size);
    let d = phase_at(screen_base + vec2<i32>(1, 1), size);
    let sample = mix(mix(a, b, fraction_screen.x), mix(c, d, fraction_screen.x), fraction_screen.y);
    let coherence = min(dot(sample.xy, sample.xy), 1.0);
    if coherence < FLOW_COHERENCE_EPSILON {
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
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("SVG 流光"),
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
        Self {
            pipeline,
            layout,
            phases: VecDeque::new(),
            loaded: VecDeque::new(),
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
                4,
            ),
            draws: Vec::new(),
            next_draw: 0,
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            blur: GlowBlur::new(device, queue),
        }
    }

    fn trim(&mut self) {
        let capacity = RESIDENT_SIZES.max(self.next_draw);
        self.phases.truncate(capacity);
        self.loaded.truncate(capacity);
        self.falloff.truncate(capacity);
        self.image.truncate(capacity);
        self.highlights.truncate(2 * capacity);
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
        let same_phase = |(map, _): &(Arc<FlowMap>, _)| Arc::ptr_eq(map, &self.map);
        if !promote(&mut pipeline.phases, same_phase) {
            let view = upload_texture(
                device,
                queue,
                "固定轮廓相位",
                [self.map.width, self.map.height],
                wgpu::TextureFormat::R32Uint,
                self.map.pixels.as_flattened(),
                4,
            );
            pipeline.phases.push_front((self.map.clone(), view));
        }
        let size = [self.mask.width, self.mask.height];
        if !promote(&mut pipeline.loaded, |entry| {
            Arc::ptr_eq(&entry.mask, &self.mask)
        }) {
            let mask = upload_texture(
                device,
                queue,
                "SVG 实体剪影",
                size,
                wgpu::TextureFormat::R8Unorm,
                &self.mask.pixels,
                1,
            );
            let blurred = pipeline.blur.render(device, queue, &mask, size);
            pipeline.loaded.push_front(LoadedGlow {
                mask: self.mask.clone(),
                mask_view: mask,
                blurred,
            });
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
                [256, 1],
                wgpu::TextureFormat::Rg32Float,
                &bytes,
                8,
            );
            pipeline.falloff.push_front((colors, texture));
        }

        load_image(&mut pipeline.image, device, queue, &self.image, "SVG 底图");
        let [highlight, unlit] = if let Some(patch) = &self.highlight {
            [&patch.image, &patch.unlit].map(|image| {
                load_image(
                    &mut pipeline.highlights,
                    device,
                    queue,
                    image,
                    "SVG 局部高亮",
                );
                pipeline.highlights[0].1.clone()
            })
        } else {
            [
                pipeline.empty_highlight.clone(),
                pipeline.empty_highlight.clone(),
            ]
        };
        let loaded = &pipeline.loaded[0];
        let textures = [
            &pipeline.phases[0].1,
            &loaded.mask_view,
            &loaded.blurred,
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
            let mut entries: Vec<_> = [0, 2, 3, 4, 5, 7, 8]
                .into_iter()
                .zip(textures)
                .map(|(binding, view)| wgpu::BindGroupEntry {
                    binding,
                    resource: wgpu::BindingResource::TextureView(view),
                })
                .collect();
            entries.extend([
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::Sampler(&pipeline.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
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

// 保留当前分档和上一分档，来回缩放时复用显存。
pub(super) const RESIDENT_SIZES: usize = 2;

pub(super) fn promote<T>(cache: &mut VecDeque<T>, matches: impl FnMut(&T) -> bool) -> bool {
    let mut matches = matches;
    if cache.front().is_some_and(&mut matches) {
        return true;
    }
    let Some(entry) = cache
        .iter()
        .position(matches)
        .and_then(|index| cache.remove(index))
    else {
        return false;
    };
    cache.push_front(entry);
    true
}

fn load_image(
    cache: &mut VecDeque<(image::Id, wgpu::TextureView)>,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    handle: &image::Handle,
    label: &str,
) {
    let id = handle.id();
    if !promote(cache, |(cached, _)| *cached == id) {
        let image::Handle::Rgba {
            width,
            height,
            pixels,
            ..
        } = handle
        else {
            unreachable!("SVG 纹理必须是已解码 RGBA");
        };
        let view = upload_texture(
            device,
            queue,
            label,
            [*width, *height],
            wgpu::TextureFormat::Rgba8Unorm,
            pixels,
            4,
        );
        cache.push_front((id, view));
    }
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

fn upload_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    size: [u32; 2],
    format: wgpu::TextureFormat,
    pixels: &[u8],
    bytes_per_pixel: u32,
) -> wgpu::TextureView {
    let size = wgpu::Extent3d {
        width: size[0],
        height: size[1],
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    write_texture(queue, &texture, pixels, bytes_per_pixel);
    texture.create_view(&Default::default())
}

fn write_texture(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    pixels: &[u8],
    bytes_per_pixel: u32,
) {
    let size = texture.size();
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        pixels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size.width * bytes_per_pixel),
            rows_per_image: Some(size.height),
        },
        size,
    );
}

/// 六次分离卷积只在剪影变化时执行，工作组共享邻域，避免每个输出像素重复读取显存。
struct GlowBlur {
    pipeline: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
    parameters: Vec<wgpu::Buffer>,
}

impl GlowBlur {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("光晕卷积"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::R32Float,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("共享邻域三次盒式模糊"), source: wgpu::ShaderSource::Wgsl(r#"
struct Parameters { radius: u32, vertical: u32 }
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var destination: texture_storage_2d<r32float, write>;
@group(0) @binding(2) var<uniform> parameters: Parameters;
var<workgroup> samples: array<f32, 182>;
@compute @workgroup_size(128)
fn main(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    let size = vec2<i32>(textureDimensions(source));
    let base = i32(group.x * 128u) - i32(parameters.radius);
    for (var index = lane; index < 128u + 2u * parameters.radius; index += 128u) {
        var point = vec2<i32>(base + i32(index), i32(group.y));
        if parameters.vertical != 0u { point = point.yx; }
        var value = 0.0;
        if all(point >= vec2<i32>(0)) && all(point < size) { value = textureLoad(source, point, 0).x; }
        samples[index] = value;
    }
    workgroupBarrier();
    var point = vec2<i32>(i32(group.x * 128u + lane), i32(group.y));
    if parameters.vertical != 0u { point = point.yx; }
    if all(point < size) {
        var sum = 0.0;
        for (var offset = 0u; offset <= 2u * parameters.radius; offset++) { sum += samples[lane + offset]; }
        textureStore(destination, point, vec4<f32>(sum / f32(2u * parameters.radius + 1u)));
    }
}

"#.into()) });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("光晕卷积"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let parameters = (0..6)
            .map(|pass| {
                let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: None,
                    size: 8,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                let bytes =
                    [OUTER_BLUR_RADII[pass / 2] as u32, (pass % 2) as u32].map(u32::to_le_bytes);
                queue.write_buffer(&buffer, 0, bytes.as_flattened());
                buffer
            })
            .collect();
        Self {
            pipeline,
            layout,
            parameters,
        }
    }

    fn render(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        mask: &wgpu::TextureView,
        size: [u32; 2],
    ) -> wgpu::TextureView {
        let views = [0, 1].map(|_| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("光晕卷积缓冲"),
                    size: wgpu::Extent3d {
                        width: size[0],
                        height: size[1],
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::R32Float,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING
                        | wgpu::TextureUsages::STORAGE_BINDING
                        | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("光晕卷积"),
        });
        for pass in 0..6 {
            let source = if pass == 0 {
                mask
            } else {
                &views[(pass - 1) % 2]
            };
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(source),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&views[pass % 2]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: self.parameters[pass].as_entire_binding(),
                    },
                ],
            });
            let mut compute = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: None,
                timestamp_writes: None,
            });
            compute.set_pipeline(&self.pipeline);
            compute.set_bind_group(0, &bind, &[]);
            let dimensions = if pass % 2 == 0 {
                size
            } else {
                [size[1], size[0]]
            };
            compute.dispatch_workgroups(dimensions[0].div_ceil(128), dimensions[1], 1);
        }
        queue.submit([encoder.finish()]);
        views[1].clone()
    }
}

#[cfg(test)]
#[path = "../../tests/src/graphics/flow_test.rs"]
mod tests;
