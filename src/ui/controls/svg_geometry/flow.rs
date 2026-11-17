//! 手柄流光的动画计时、GPU纹理与绘制管线。

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use iced::{Event, Rectangle, mouse, wgpu, window};
use iced::{
    advanced::{graphics::color, image},
    widget::shader,
};

use super::glow::{FlowMap, GlowMask, OUTER_BLUR_RADII, OUTER_GLOW_OPACITY, glow_falloff};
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

pub(super) struct FlowProgram(
    pub(super) Arc<FlowMap>,
    pub(super) Arc<GlowMask>,
    pub(super) image::Handle,
);

pub(super) struct FlowAnimation {
    start: Instant,
    pub(super) elapsed: f32,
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
            glow_color: color::pack(crate::ui::theme::controller_glow()).components(),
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
    glow_color: [f32; 4],
    phase: f32,
    breath: f32,
}

pub(super) struct FlowPipeline {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    uniform: wgpu::Buffer,
    phase: Option<(Arc<FlowMap>, wgpu::TextureView)>,
    loaded: Option<LoadedGlow>,
    image: Option<(image::Id, wgpu::TextureView)>,
    bind: Option<wgpu::BindGroup>,
    sampler: wgpu::Sampler,
    blur: GlowBlur,
}

struct LoadedGlow {
    mask: Arc<GlowMask>,
    revision: u64,
    mask_view: wgpu::TextureView,
    blurred: wgpu::TextureView,
    falloff: wgpu::TextureView,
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
                texture_entry(2),
                texture_entry(3),
                texture_entry(4),
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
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
@group(0) @binding(6) var controller_sampler: sampler;
fn phase_at(point: vec2<i32>, size: vec2<i32>) -> vec2<f32> {
    return unpack2x16snorm(textureLoad(field, clamp(point, vec2<i32>(0), size - 1), 0).x);
}
struct Vertex { @builtin(position) position: vec4<f32>, @location(0) uv: vec2<f32> }
@vertex fn vs(@builtin(vertex_index) index: u32) -> Vertex {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return Vertex(vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), uv);
}
@fragment fn fs(vertex: Vertex) -> @location(0) vec4<f32> {
    let image = textureSample(controller, controller_sampler, vertex.uv);
    let foreground = vec4<f32>(image.rgb * image.a, image.a);
    if image.a == 1.0 { return foreground; }
    let screen_size = vec2<i32>(textureDimensions(mask));
    let screen_position = vertex.uv * vec2<f32>(screen_size) - 0.5;
    let screen_base = vec2<i32>(floor(screen_position));
    if textureLoad(mask, clamp(vec2<i32>(vertex.uv * vec2<f32>(screen_size)), vec2<i32>(0), screen_size - 1), 0).x > 0.5 {
        return foreground;
    }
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
        return foreground + vec4<f32>(parameters.glow_color.rgb * glow.x, glow.x) * (1.0 - foreground.a);
    }
    let progress = atan2(sample.y, sample.x) / 6.28318530718;
    let distance = abs(fract(progress - parameters.animation.x + 0.5) - 0.5);
    let beam = max(0.0, 1.0 - distance / FLOW_BEAM_HALF_WIDTH);
    let alpha = min(glow.y * FLOW_ALPHA_GAIN, 1.0) * beam * beam * (3.0 - 2.0 * beam) * parameters.animation.y * coherence;
    let background = vec4<f32>(parameters.glow_color.rgb * glow.x + parameters.color.rgb * alpha * (1.0 - glow.x), glow.x + alpha * (1.0 - glow.x));
    return foreground + background * (1.0 - foreground.a);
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
            loaded: None,
            image: None,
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
            pipeline.loaded = None;
            pipeline.bind = None;
        }
        let revision = crate::ui::theme::revision();
        if pipeline.loaded.as_ref().is_none_or(|loaded| {
            !Arc::ptr_eq(&loaded.mask, &self.mask) || loaded.revision != revision
        }) {
            let size = [self.mask.width, self.mask.height];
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
            let falloff = glow_falloff(
                crate::ui::theme::background(),
                crate::ui::theme::controller_glow(),
                OUTER_BLUR_RADII,
                OUTER_GLOW_OPACITY,
            );
            let bytes: Vec<u8> = falloff
                .iter()
                .flatten()
                .flat_map(|value| value.to_le_bytes())
                .collect();
            let falloff = upload_texture(
                device,
                queue,
                "光晕衰减表",
                [256, 1],
                wgpu::TextureFormat::Rg32Float,
                &bytes,
                8,
            );
            pipeline.loaded = Some(LoadedGlow {
                mask: self.mask.clone(),
                revision,
                mask_view: mask,
                blurred,
                falloff,
            });
            pipeline.bind = None;
        }
        if pipeline
            .image
            .as_ref()
            .is_none_or(|(id, _)| *id != self.image.id())
        {
            let image::Handle::Rgba {
                width,
                height,
                pixels,
                ..
            } = &self.image
            else {
                unreachable!("手柄底图必须是已解码RGBA");
            };
            match pipeline.image.as_mut() {
                Some((id, view))
                    if view.texture().width() == *width && view.texture().height() == *height =>
                {
                    write_texture(queue, view.texture(), pixels, 4);
                    *id = self.image.id();
                }
                _ => {
                    let view = upload_texture(
                        device,
                        queue,
                        "手柄独立底图",
                        [*width, *height],
                        wgpu::TextureFormat::Rgba8Unorm,
                        pixels,
                        4,
                    );
                    pipeline.image = Some((self.image.id(), view));
                    pipeline.bind = None;
                }
            }
        }
        if pipeline.bind.is_none() {
            let loaded = pipeline.loaded.as_ref().unwrap();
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
                        resource: wgpu::BindingResource::TextureView(&loaded.falloff),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::TextureView(
                            &pipeline.image.as_ref().unwrap().1,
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
        let values = [
            self.color[0],
            self.color[1],
            self.color[2],
            self.color[3],
            self.glow_color[0],
            self.glow_color[1],
            self.glow_color[2],
            self.glow_color[3],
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

fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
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

/// 六次分离卷积只在剪影尺寸变化时执行，工作组共享邻域，避免每个输出像素重复读取显存。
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
mod tests {
    use super::*;
    use crate::ui::controls::svg_geometry::glow::{render_outer_glow, silhouette};
    use resvg::tiny_skia;

    #[test]
    #[ignore = "需要GPU的卷积数值回归"]
    fn gpu_blur_matches_the_cpu_reference() {
        let runtime = <iced::executor::Default as iced::executor::Executor>::new().unwrap();
        let (device, queue) = runtime.block_on(async {
            let instance = wgpu::Instance::default();
            let adapter = instance.request_adapter(&Default::default()).await.unwrap();
            adapter.request_device(&Default::default()).await.unwrap()
        });
        let mut linework = tiny_skia::Pixmap::new(144, 122).unwrap();
        let mut paint = tiny_skia::Paint::default();
        paint.set_color(tiny_skia::Color::WHITE);
        linework.fill_rect(
            tiny_skia::Rect::from_xywh(25.0, 15.0, 94.0, 86.0).unwrap(),
            &paint,
            tiny_skia::Transform::identity(),
            None,
        );
        let (_, expected, _) = render_outer_glow(&linework);
        let mask = silhouette(&linework);
        let view = upload_texture(
            &device,
            &queue,
            "卷积回归剪影",
            [mask.width, mask.height],
            wgpu::TextureFormat::R8Unorm,
            &mask.pixels,
            1,
        );
        let blurred = GlowBlur::new(&device, &queue).render(
            &device,
            &queue,
            &view,
            [mask.width, mask.height],
        );
        let row_bytes = (mask.width * 4).div_ceil(256) * 256;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (row_bytes * mask.height) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: blurred.texture(),
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row_bytes),
                    rows_per_image: Some(mask.height),
                },
            },
            wgpu::Extent3d {
                width: mask.width,
                height: mask.height,
                depth_or_array_layers: 1,
            },
        );
        let submission = queue.submit([encoder.finish()]);
        let (sender, receiver) = std::sync::mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                sender.send(result).unwrap();
            });
        device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: None,
            })
            .unwrap();
        receiver.recv().unwrap().unwrap();
        let data = buffer.slice(..).get_mapped_range();
        for y in 0..mask.height as usize {
            for x in 0..mask.width as usize {
                let offset = y * row_bytes as usize + x * 4;
                let actual =
                    f32::from_le_bytes(data[offset..offset + 4].try_into().unwrap()) * 255.0;
                assert!(
                    (actual - expected[y * mask.width as usize + x]).abs() < 0.01,
                    "GPU卷积在({x},{y})偏离CPU参考"
                );
            }
        }
    }
}
