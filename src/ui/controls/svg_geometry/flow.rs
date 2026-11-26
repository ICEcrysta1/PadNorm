//! 手柄流光的动画计时、GPU纹理与绘制管线。

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

use iced::Color;
use iced::Event;
use iced::Rectangle;
use iced::advanced::graphics::color;
use iced::advanced::image;
use iced::mouse;
use iced::wgpu;
use iced::widget::shader;
use iced::window;

use super::glow::FlowMap;
use super::glow::GlowMask;
use super::glow::OUTER_BLUR_RADII;
use super::glow::OUTER_GLOW_OPACITY;
use super::glow::glow_falloff;
use super::svg::IMAGE_PADDING;

// 流光计时、亮度与沿轮廓的长度；空间场精度参数集中在 glow.rs 文件头部。
/// 流光绕闭合轮廓一圈的秒数；调大会减慢移动速度。
const FLOW_PERIOD_SECONDS: f32 = 15.0;
/// 呼吸亮度完成一个周期的秒数；调大会减慢明暗变化。
const BREATH_PERIOD_SECONDS: f32 = 4.0;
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
const IMAGE_PADDING_PIXELS: f32 = IMAGE_PADDING * 2.0;

#[derive(Clone)]
pub(super) struct FlowProgram(
    pub(super) Arc<FlowMap>,
    pub(super) Arc<GlowMask>,
    // GPU 需要先对预乘颜色插值，再与外发光合成。
    pub(super) image::Handle,
);

pub(super) struct FlowAnimation {
    start: Instant,
    background_gen: u64,
    pub(super) elapsed: f32,
}

impl Default for FlowAnimation {
    fn default() -> Self {
        Self {
            start: Instant::now(),
            background_gen: crate::ui::background_state().0,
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
            let (generation, background) = crate::ui::background_state();
            // 后台代数变化且当前可见，说明上一帧以来经历过后台（最小化期间可能无重绘
            // 投递，不能靠在后台观察到事件来标记）：把起点平移到「当前时刻 - 已播放时长」
            // 从冻结相位续播，吸收后台时长。前台高负载的慢帧不改变代数，照常按墙钟推进。
            let resumed = generation != state.background_gen && !background;
            state.background_gen = generation;
            // 最小化或前台有全屏应用时冻结画面：保留上一帧光效，不推进相位也不请求新帧；
            // 仅失焦但窗口仍可见（并排）时继续动画。
            if background {
                return None;
            }
            if resumed {
                state.start = *now - Duration::from_secs_f32(state.elapsed);
            }
            state.elapsed = now.saturating_duration_since(state.start).as_secs_f32();
            Some(shader::Action::request_redraw_at(
                *now + Duration::from_millis(REDRAW_INTERVAL_MS),
            ))
        } else {
            None
        }
    }

    fn draw(&self, state: &Self::State, _: mouse::Cursor, _: Rectangle) -> FlowPrimitive {
        FlowPrimitive {
            map: self.0.clone(),
            mask: self.1.clone(),
            image: self.2.clone(),
            color: color::pack(crate::ui::theme::controller_flow()).components(),
            falloff_colors: [
                crate::ui::theme::background(),
                crate::ui::theme::controller_glow(),
            ],
            phase: (state.elapsed / FLOW_PERIOD_SECONDS).fract(),
            breath: BREATH_BASE
                + BREATH_AMPLITUDE
                    * (state.elapsed * std::f32::consts::TAU / BREATH_PERIOD_SECONDS).sin(),
        }
    }
}

#[derive(Debug)]
pub(super) struct FlowPrimitive {
    map: Arc<FlowMap>,
    mask: Arc<GlowMask>,
    image: image::Handle,
    color: [f32; 4],
    falloff_colors: [Color; 2],
    phase: f32,
    breath: f32,
}

pub(super) struct FlowPipeline {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    uniform: wgpu::Buffer,
    phase: Option<(Arc<FlowMap>, wgpu::TextureView)>,
    loaded: VecDeque<LoadedGlow>,
    falloff: Option<([Color; 2], wgpu::TextureView)>,
    image: VecDeque<(image::Id, wgpu::TextureView)>,
    bind: Option<wgpu::BindGroup>,
    sampler: wgpu::Sampler,
    blur: GlowBlur,
}

struct LoadedGlow {
    map: Arc<FlowMap>,
    size: [u32; 2],
    mask_view: wgpu::TextureView,
    blurred: wgpu::TextureView,
}

impl shader::Pipeline for FlowPipeline {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("手柄流光"),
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
struct Parameters { color: vec4<f32>, glow_color: vec4<f32>, animation: vec4<f32> }
@group(0) @binding(0) var field: texture_2d<u32>;
@group(0) @binding(1) var<uniform> parameters: Parameters;
@group(0) @binding(2) var mask: texture_2d<f32>;
@group(0) @binding(3) var blurred: texture_2d<f32>;
@group(0) @binding(4) var falloff: texture_2d<f32>;
@group(0) @binding(5) var controller: texture_2d<f32>;
@group(0) @binding(6) var linear_sampler: sampler;
fn phase_at(point: vec2<i32>, size: vec2<i32>) -> vec2<f32> {
    return unpack2x16snorm(textureLoad(field, clamp(point, vec2<i32>(0), size - 1), 0).x);
}
struct Vertex { @builtin(position) position: vec4<f32>, @location(0) uv: vec2<f32> }
@vertex fn vs(@builtin(vertex_index) index: u32) -> Vertex {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return Vertex(vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), uv);
}
@fragment fn fs(vertex: Vertex) -> @location(0) vec4<f32> {
    let foreground = textureSample(controller, linear_sampler, vertex.uv);
    if foreground.a == 1.0 { return foreground; }
    var interior = textureSampleLevel(mask, linear_sampler, vertex.uv, 0.0).x;
    if interior > 0.0 {
        // 双倍分辨率下退让一逻辑像素，让光覆盖描边外侧的抗锯齿边缘。
        interior = min(interior, min(
            min(textureSampleLevel(mask, linear_sampler, vertex.uv, 0.0, vec2<i32>(-2, -2)).x,
                textureSampleLevel(mask, linear_sampler, vertex.uv, 0.0, vec2<i32>( 2, -2)).x),
            min(textureSampleLevel(mask, linear_sampler, vertex.uv, 0.0, vec2<i32>(-2,  2)).x,
                textureSampleLevel(mask, linear_sampler, vertex.uv, 0.0, vec2<i32>( 2,  2)).x)));
    }
    let exposure = (1.0 - interior) * (1.0 - foreground.a);
    if exposure == 0.0 { return foreground; }
    let screen_size = vec2<i32>(textureDimensions(mask));
    let screen_position = vertex.uv * vec2<f32>(screen_size) - 0.5;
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
    if glow.x == 0.0 && glow.y == 0.0 { return foreground; }
    let size = vec2<i32>(textureDimensions(field));
    let position = (vertex.uv * vec2<f32>(screen_size) - IMAGE_PADDING) * parameters.animation.z + IMAGE_PADDING - 0.5;
    let base = vec2<i32>(floor(position));
    let fraction = fract(position);
    let a = phase_at(base, size);
    let b = phase_at(base + vec2<i32>(1, 0), size);
    let c = phase_at(base + vec2<i32>(0, 1), size);
    let d = phase_at(base + vec2<i32>(1, 1), size);
    let sample = mix(mix(a, b, fraction.x), mix(c, d, fraction.x), fraction.y);
    let coherence = min(dot(sample.xy, sample.xy), 1.0);
    if coherence < FLOW_COHERENCE_EPSILON {
        return foreground + vec4<f32>(parameters.glow_color.rgb * glow.x, glow.x) * exposure;
    }
    let progress = atan2(sample.y, sample.x) / 6.28318530718;
    let distance = abs(fract(progress - parameters.animation.x + 0.5) - 0.5);
    let beam = max(0.0, 1.0 - distance / FLOW_BEAM_HALF_WIDTH);
    let alpha = min(glow.y * FLOW_ALPHA_GAIN, 1.0) * beam * beam * (3.0 - 2.0 * beam) * parameters.animation.y * coherence;
    let background = vec4<f32>(parameters.glow_color.rgb * glow.x + parameters.color.rgb * alpha * (1.0 - glow.x), glow.x + alpha * (1.0 - glow.x));
    return foreground + background * exposure;
}
"#).into()),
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
            size: 48,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipeline,
            layout,
            uniform,
            loaded: VecDeque::new(),
            falloff: None,
            image: VecDeque::new(),
            bind: None,
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            phase: None,
            blur: GlowBlur::new(device, queue),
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
            .phase
            .as_ref()
            .is_none_or(|(map, _)| !Arc::ptr_eq(map, &self.map))
        {
            let view = upload_texture(
                device,
                queue,
                "固定轮廓相位",
                [self.map.width, self.map.height],
                wgpu::TextureFormat::R32Uint,
                self.map.pixels.as_flattened(),
                4,
            );
            pipeline.phase = Some((self.map.clone(), view));
            pipeline.bind = None;
        }
        let size = [self.mask.width, self.mask.height];
        let same_glow =
            |entry: &LoadedGlow| entry.size == size && Arc::ptr_eq(&entry.map, &self.map);
        if !pipeline.loaded.front().is_some_and(same_glow) {
            if !promote(&mut pipeline.loaded, same_glow) {
                let mask = upload_texture(
                    device,
                    queue,
                    "手柄实体剪影",
                    size,
                    wgpu::TextureFormat::R8Unorm,
                    &self.mask.pixels,
                    1,
                );
                let blurred = pipeline.blur.render(device, queue, &mask, size);
                pipeline.loaded.push_front(LoadedGlow {
                    map: self.map.clone(),
                    size,
                    mask_view: mask,
                    blurred,
                });
                pipeline.loaded.truncate(RESIDENT_SIZES);
            }
            pipeline.bind = None;
        }
        let colors = self.falloff_colors;
        if pipeline
            .falloff
            .as_ref()
            .is_none_or(|(cached, _)| *cached != colors)
        {
            let falloff = glow_falloff(colors[0], colors[1], OUTER_BLUR_RADII, OUTER_GLOW_OPACITY);
            let bytes: Vec<u8> = falloff
                .iter()
                .flatten()
                .flat_map(|value| value.to_le_bytes())
                .collect();
            if let Some((cached, texture)) = &mut pipeline.falloff {
                write_texture(queue, texture.texture(), &bytes, 8);
                *cached = colors;
            } else {
                let texture = upload_texture(
                    device,
                    queue,
                    "光晕衰减表",
                    [256, 1],
                    wgpu::TextureFormat::Rg32Float,
                    &bytes,
                    8,
                );
                pipeline.falloff = Some((colors, texture));
            }
        }
        let image_id = self.image.id();
        let same_image = |(id, _): &(image::Id, wgpu::TextureView)| *id == image_id;
        if !pipeline.image.front().is_some_and(same_image) {
            if !promote(&mut pipeline.image, same_image) {
                let image::Handle::Rgba {
                    width,
                    height,
                    pixels,
                    ..
                } = &self.image
                else {
                    unreachable!("手柄底图必须是已解码RGBA");
                };
                let existing = pipeline.image.iter().position(|(_, view)| {
                    view.texture().width() == *width && view.texture().height() == *height
                });
                let view = match existing.and_then(|index| pipeline.image.remove(index)) {
                    Some((_, view)) => {
                        write_texture(queue, view.texture(), pixels, 4);
                        view
                    }
                    None => upload_texture(
                        device,
                        queue,
                        "手柄独立底图",
                        [*width, *height],
                        wgpu::TextureFormat::Rgba8Unorm,
                        pixels,
                        4,
                    ),
                };
                pipeline.image.push_front((image_id, view));
                pipeline.image.truncate(RESIDENT_SIZES);
            }
            pipeline.bind = None;
        }
        if pipeline.bind.is_none() {
            let loaded = pipeline.loaded.front().unwrap();
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &pipeline.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(
                            &pipeline.phase.as_ref().unwrap().1,
                        ),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&loaded.mask_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&loaded.blurred),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(
                            &pipeline.falloff.as_ref().unwrap().1,
                        ),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::TextureView(
                            &pipeline.image.front().unwrap().1,
                        ),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: wgpu::BindingResource::Sampler(&pipeline.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: pipeline.uniform.as_entire_binding(),
                    },
                ],
            });
            pipeline.bind = Some(bind);
        }
        let glow_color = color::pack(colors[1]).components();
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
            (self.map.width as f32 - 2.0 * IMAGE_PADDING_PIXELS)
                / (self.mask.width as f32 - 2.0 * IMAGE_PADDING_PIXELS),
            0.0,
        ];
        let bytes = values.map(f32::to_le_bytes);
        queue.write_buffer(&pipeline.uniform, 0, bytes.as_flattened());
    }

    fn draw(&self, pipeline: &FlowPipeline, pass: &mut wgpu::RenderPass<'_>) -> bool {
        pass.set_pipeline(&pipeline.pipeline);
        pass.set_bind_group(0, pipeline.bind.as_ref().unwrap(), &[]);
        pass.draw(0..3, 0..1);
        true
    }
}

// 保留当前分档和上一分档，来回缩放时复用显存。
const RESIDENT_SIZES: usize = 2;

fn promote<T>(cache: &mut VecDeque<T>, matches: impl FnMut(&T) -> bool) -> bool {
    let Some(index) = cache.iter().position(matches) else {
        return false;
    };
    let entry = cache.remove(index).unwrap();
    cache.push_front(entry);
    true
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
#[path = "../../../../tests/src/ui/controls/svg_geometry/flow_test.rs"]
mod tests;
