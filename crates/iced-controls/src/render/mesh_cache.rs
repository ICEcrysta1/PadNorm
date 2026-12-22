//! 把静态网格的四重采样结果保留在 GPU 上，避免每个图层每帧都解析整窗。

use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use iced::Rectangle;
use iced::Renderer;
use iced::Size;
use iced::advanced::graphics::mesh;
use iced::advanced::graphics::mesh::Renderer as _;
use iced::wgpu;
use iced::wgpu::util::DeviceExt as _;
use iced::widget::shader;
use iced_wgpu::primitive::Renderer as _;

use super::pipeline;

pub(super) fn draw(renderer: &mut Renderer, cache: mesh::Cache, viewport: Size) {
    if cache.is_empty() {
        return;
    }
    // Iced 在调用自绘图元前按原始尺寸设置视口。超长滚动内容交给原生网格裁剪。
    if let Renderer::Primary(gpu) = renderer
        && let [mesh @ mesh::Mesh::Solid { .. }] = cache.batch()
        && mesh.clip_bounds().width <= viewport.width
        && mesh.clip_bounds().height <= viewport.height
    {
        gpu.draw_primitive(
            mesh.clip_bounds(),
            CachedMesh {
                cache,
                slot: AtomicUsize::default(),
            },
        );
    } else {
        renderer.draw_mesh_cache(cache);
    }
}

#[derive(Debug)]
struct CachedMesh {
    cache: mesh::Cache,
    slot: AtomicUsize,
}

struct Tile {
    id: mesh::Id,
    version: usize,
    bounds: Rectangle,
    pixels: Rectangle<u32>,
    group: wgpu::BindGroup,
}

struct Pipeline {
    format: wgpu::TextureFormat,
    raster: wgpu::RenderPipeline,
    blit: wgpu::RenderPipeline,
    tiles: Vec<Tile>,
    next: usize,
}

const SAMPLES: u32 = 4;

impl shader::Pipeline for Pipeline {
    fn new(device: &wgpu::Device, _: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let raster = r#"
struct Vertex { @builtin(position) position: vec4<f32>, @location(0) color: vec4<f32> }
@vertex fn vs(@location(0) p: vec2<f32>, @location(1) color: vec4<f32>) -> Vertex {
    return Vertex(vec4<f32>(p, 0.0, 1.0), vec4<f32>(color.rgb * color.a, color.a));
}
@fragment fn fs(vertex: Vertex) -> @location(0) vec4<f32> { return vertex.color; }
"#;
        let blit = r#"
@group(0) @binding(0) var image: texture_2d<f32>;
@fragment fn fs(vertex: Vertex) -> @location(0) vec4<f32> {
    return textureLoad(image, vec2<i32>(vertex.uv * vec2<f32>(textureDimensions(image))), 0);
}
"#;
        Self {
            format,
            raster: pipeline::render_pipeline(
                device,
                format,
                "静态网格抗锯齿",
                None,
                raster,
                &[wgpu::VertexBufferLayout {
                    array_stride: size_of::<[f32; 6]>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x4],
                }],
                SAMPLES,
            ),
            blit: pipeline::texture_pipeline(device, format, "静态网格合成", None, blit),
            tiles: Vec::new(),
            next: 0,
        }
    }

    fn trim(&mut self) {
        self.tiles.truncate(self.next);
        self.next = 0;
    }
}

impl shader::Primitive for CachedMesh {
    type Pipeline = Pipeline;

    fn prepare(
        &self,
        pipeline: &mut Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        viewport: &shader::Viewport,
    ) {
        let screen = Rectangle::<f32>::from(Rectangle::with_size(viewport.physical_size()));
        let mut bounds = *bounds * viewport.scale_factor();
        let Some(pixels) = bounds.intersection(&screen).and_then(Rectangle::snap) else {
            return;
        };
        // 整像素平移只改变合成位置，亚像素偏移、缩放和裁剪尺寸会改变覆盖率。
        bounds.x -= pixels.x as f32;
        bounds.y -= pixels.y as f32;
        let slot = pipeline.next;
        pipeline.next += 1;
        self.slot.store(slot, Ordering::Relaxed);
        let id = self.cache.id();
        let version = self.cache.version();
        if let Some(tile) = pipeline.tiles.get_mut(slot)
            && tile.id == id
            && tile.version == version
            && tile.bounds == bounds
            && tile.pixels.width == pixels.width
            && tile.pixels.height == pixels.height
        {
            tile.pixels = pixels;
            return;
        }
        let mesh::Mesh::Solid {
            buffers,
            clip_bounds,
            ..
        } = &self.cache.batch()[0]
        else {
            unreachable!()
        };
        let size = Size::new(pixels.width, pixels.height);
        let group = pipeline.rasterize(device, queue, buffers, *clip_bounds, bounds, size);
        let tile = Tile {
            id,
            version,
            bounds,
            pixels,
            group,
        };
        if slot == pipeline.tiles.len() {
            pipeline.tiles.push(tile);
        } else {
            pipeline.tiles[slot] = tile;
        }
    }

    fn draw(&self, pipeline: &Pipeline, pass: &mut wgpu::RenderPass<'_>) -> bool {
        let tile = &pipeline.tiles[self.slot.load(Ordering::Relaxed)];
        let area = Rectangle::<f32>::from(tile.pixels);
        pass.set_viewport(area.x, area.y, area.width, area.height, 0.0, 1.0);
        pass.set_pipeline(&pipeline.blit);
        pass.set_bind_group(0, &tile.group, &[]);
        pass.draw(0..3, 0..1);
        true
    }
}

impl Pipeline {
    fn rasterize(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        buffers: &mesh::Indexed<mesh::SolidVertex2D>,
        clip: Rectangle,
        bounds: Rectangle,
        size: Size<u32>,
    ) -> wgpu::BindGroup {
        let texture = |sample_count, usage| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("静态网格"),
                    size: wgpu::Extent3d {
                        width: size.width,
                        height: size.height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count,
                    dimension: wgpu::TextureDimension::D2,
                    format: self.format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | usage,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let samples = texture(SAMPLES, wgpu::TextureUsages::empty());
        let resolved = texture(1, wgpu::TextureUsages::TEXTURE_BINDING);
        let vertices: Vec<u8> = buffers
            .indices
            .iter()
            .flat_map(|&index| {
                let vertex = buffers.vertices[index as usize];
                let [x, y] = vertex.position;
                let x = bounds.x + (x - clip.x) * bounds.width / clip.width;
                let y = bounds.y + (y - clip.y) * bounds.height / clip.height;
                let [r, g, b, a] = vertex.color.components();
                [
                    2.0 * x / size.width as f32 - 1.0,
                    1.0 - 2.0 * y / size.height as f32,
                    r,
                    g,
                    b,
                    a,
                ]
            })
            .flat_map(f32::to_le_bytes)
            .collect();
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("静态网格顶点"),
            contents: &vertices,
            usage: wgpu::BufferUsages::VERTEX,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("静态网格抗锯齿"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &samples,
                    resolve_target: Some(&resolved),
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.raster);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..buffers.indices.len() as u32, 0..1);
        }
        queue.submit([encoder.finish()]);
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("静态网格合成"),
            layout: &self.blit.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&resolved),
            }],
        })
    }
}
