//! 自绘控件、图像和着色器使用的渲染器接口。

mod backend;
mod corners;
pub(crate) mod text;

pub use backend::Renderer;
pub(crate) use corners::corner_inset;
pub(crate) use corners::fit_radius;
pub use iced::advanced::Layout;
pub use iced::advanced::Renderer as CoreRenderer;
pub use iced::advanced::Widget;
pub use iced::advanced::graphics::color;
pub use iced::advanced::graphics::geometry;
pub use iced::advanced::graphics::mesh;
pub use iced::advanced::image;
pub use iced::advanced::layout;
#[cfg(any(test, feature = "test-support"))]
pub use iced::advanced::overlay;
pub use iced::advanced::renderer;
pub use iced::advanced::svg as svg_renderer;
pub use iced::advanced::widget;
pub(crate) use iced::wgpu;
use iced::wgpu::util::DeviceExt as _;
pub(crate) use iced::widget::shader;

/// 使用全屏三角形合成预乘透明度纹理，顶点由着色器生成。
pub(crate) fn texture_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    label: &str,
    layout: Option<&wgpu::PipelineLayout>,
    shader: &wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout,
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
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
    })
}

pub(crate) fn upload_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    size: [u32; 2],
    format: wgpu::TextureFormat,
    pixels: &[u8],
) -> wgpu::TextureView {
    let size = wgpu::Extent3d {
        width: size[0],
        height: size[1],
        depth_or_array_layers: 1,
    };
    device
        .create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some(label),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            Default::default(),
            pixels,
        )
        .create_view(&Default::default())
}

/// 自动模式检查所选适配器的着色器能力，并让宿主判断当前桌面能否使用该适配器。
pub async fn prefer_software_renderer(avoid_adapter: impl FnOnce(&str, bool) -> bool) -> bool {
    let backends = wgpu::Backends::from_env().unwrap_or(wgpu::Backends::all())
        & wgpu::Instance::enabled_backend_features();
    if backends.is_empty() {
        return true;
    }
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends,
        flags: wgpu::InstanceFlags::empty(),
        ..Default::default()
    });
    // 与 Iced 的合成器使用相同电源偏好，检查实际选择，不能由其他适配器的能力代替。
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::from_env()
                .unwrap_or(wgpu::PowerPreference::HighPerformance),
            ..Default::default()
        })
        .await;
    adapter.map_or(true, |adapter| {
        let info = adapter.get_info();
        avoid_adapter(&info.name, info.device_type == wgpu::DeviceType::Cpu)
            || !adapter
                .get_downlevel_capabilities()
                .flags
                .contains(wgpu::DownlevelFlags::SHADER_F16_IN_F32)
    })
}

/// 将顶点两两交错排列的连续描边转成同形状的填充轮廓。
pub fn strip_outline(vertices: &[mesh::SolidVertex2D]) -> geometry::Path {
    geometry::Path::new(|builder| {
        let point = |vertex: &mesh::SolidVertex2D| {
            let [x, y] = vertex.position;
            iced::Point::new(x, y)
        };
        let (pairs, _) = vertices.as_chunks::<2>();
        if let Some((first, rest)) = pairs.split_first() {
            builder.move_to(point(&first[0]));
            for pair in rest {
                builder.line_to(point(&pair[0]));
            }
            for pair in pairs.iter().rev() {
                builder.line_to(point(&pair[1]));
            }
            builder.close();
        }
    })
}
