//! 手柄流光的动画计时、GPU纹理与绘制管线。

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use iced::{Event, Rectangle, mouse, wgpu, window};
use iced::{advanced::graphics::color, widget::shader};

use super::glow::FlowMap;

pub(super) struct FlowProgram(pub(super) Arc<FlowMap>);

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
                *now + Duration::from_millis(16),
            ))
        } else {
            None
        }
    }

    fn draw(&self, state: &Self::State, _: mouse::Cursor, _: Rectangle) -> FlowPrimitive {
        FlowPrimitive {
            map: self.0.clone(),
            color: color::pack(crate::ui::theme::controller_flow()).components(),
            phase: (state.elapsed / 15.0).fract(),
            breath: 0.78 + 0.22 * (state.elapsed * std::f32::consts::TAU / 4.0).sin(),
        }
    }
}

#[derive(Debug)]
pub(super) struct FlowPrimitive {
    map: Arc<FlowMap>,
    color: [f32; 4],
    phase: f32,
    breath: f32,
}

pub(super) struct FlowPipeline {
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
    let beam = max(0.0, 1.0 - distance / 0.3);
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
