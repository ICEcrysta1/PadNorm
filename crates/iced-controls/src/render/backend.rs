//! 渲染后端选择、图层与合成，以及软件渲染的网格轮廓转换。

use std::borrow::Cow;
use std::sync::OnceLock;

use iced::Background;
use iced::Color;
use iced::Font;
use iced::Pixels;
use iced::Rectangle;
use iced::Renderer as NativeRenderer;
use iced::Size;
use iced::Transformation;
use iced::advanced::graphics;
use iced::advanced::graphics::compositor;
use iced::advanced::graphics::geometry;
use iced::advanced::graphics::mesh;
use iced::advanced::image;
use iced::advanced::renderer;
use iced::advanced::svg;
use iced::wgpu;

use super::corners::Corners;

// Iced 创建合成器时不接收应用状态，平台兼容性判断由宿主在启动时提供。
static AVOID_ADAPTER: OnceLock<fn(&str, bool) -> bool> = OnceLock::new();

/// 注册宿主的显卡兼容性检查，仅在自动选择渲染器时使用。
pub fn set_adapter_filter(avoid: fn(&str, bool) -> bool) {
    let _ = AVOID_ADAPTER.set(avoid);
}

async fn supported(backends: wgpu::Backends, avoid: impl FnOnce(&str, bool) -> bool) -> bool {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends,
        flags: wgpu::InstanceFlags::empty(),
        ..Default::default()
    });
    // 与 Iced 的合成器使用相同电源偏好，检查实际选择的适配器。
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::from_env()
                .unwrap_or(wgpu::PowerPreference::HighPerformance),
            ..Default::default()
        })
        .await;
    adapter.is_ok_and(|adapter| {
        let info = adapter.get_info();
        !avoid(&info.name, info.device_type == wgpu::DeviceType::Cpu)
            && adapter
                .get_downlevel_capabilities()
                .flags
                .contains(wgpu::DownlevelFlags::SHADER_F16_IN_F32)
    })
}

pub struct Renderer {
    pub(super) inner: NativeRenderer,
    viewport: Size,
    corners: Corners,
    pub(super) text_viewport: Option<Rectangle>,
    pub(crate) button_background: Option<Color>,
}

impl Renderer {
    fn wrap(inner: NativeRenderer) -> Self {
        Self {
            inner,
            viewport: Size::ZERO,
            corners: Corners::default(),
            text_viewport: None,
            button_background: None,
        }
    }

    pub fn is_software(&self) -> bool {
        matches!(self.inner, NativeRenderer::Secondary(_))
    }

    pub(crate) fn shader(&mut self) -> Option<&mut NativeRenderer> {
        (!self.is_software()).then(|| self.flush())
    }

    // 切换裁剪、变换或图元之前，先在当前坐标系提交积累的矩形。
    fn flush(&mut self) -> &mut NativeRenderer {
        self.corners.flush(&mut self.inner, self.viewport);
        &mut self.inner
    }
}

impl renderer::Renderer for Renderer {
    fn fill_quad(&mut self, quad: renderer::Quad, background: impl Into<Background>) {
        self.corners.fill(&mut self.inner, quad, background.into());
    }

    fn reset(&mut self, new_bounds: Rectangle) {
        self.viewport = new_bounds.size();
        self.corners.reset();
        self.inner.reset(new_bounds);
    }

    fn start_layer(&mut self, bounds: Rectangle) {
        let bounds = self.text_clip(bounds);
        self.flush().start_layer(bounds);
        self.corners.start_layer();
    }

    fn end_layer(&mut self) {
        self.flush().end_layer();
        self.corners.end_layer();
    }

    fn start_transformation(&mut self, transformation: Transformation) {
        self.flush().start_transformation(transformation);
    }

    fn end_transformation(&mut self) {
        self.flush().end_transformation();
    }

    fn allocate_image(
        &mut self,
        handle: &image::Handle,
        callback: impl FnOnce(Result<image::Allocation, image::Error>) + Send + 'static,
    ) {
        self.inner.allocate_image(handle, callback);
    }
}

impl image::Renderer for Renderer {
    type Handle = image::Handle;

    fn load_image(&self, handle: &Self::Handle) -> Result<image::Allocation, image::Error> {
        self.inner.load_image(handle)
    }

    fn measure_image(&self, handle: &Self::Handle) -> Option<Size<u32>> {
        self.inner.measure_image(handle)
    }

    fn draw_image(&mut self, image: image::Image, bounds: Rectangle, clip: Rectangle) {
        self.inner.draw_image(image, bounds, clip);
    }
}

impl svg::Renderer for Renderer {
    fn measure_svg(&self, handle: &svg::Handle) -> Size<u32> {
        self.inner.measure_svg(handle)
    }

    fn draw_svg(&mut self, svg: svg::Svg, bounds: Rectangle, clip: Rectangle) {
        self.inner.draw_svg(svg, bounds, clip);
    }
}

impl mesh::Renderer for Renderer {
    fn draw_mesh(&mut self, mesh: mesh::Mesh) {
        self.flush().draw_mesh(mesh);
    }

    fn draw_mesh_cache(&mut self, cache: mesh::Cache) {
        self.flush();
        super::mesh_cache::draw(&mut self.inner, cache, self.viewport);
    }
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

impl geometry::Renderer for Renderer {
    type Geometry = <NativeRenderer as geometry::Renderer>::Geometry;
    type Frame = <NativeRenderer as geometry::Renderer>::Frame;

    fn new_frame(&self, bounds: Rectangle) -> Self::Frame {
        self.inner.new_frame(bounds)
    }

    fn draw_geometry(&mut self, geometry: Self::Geometry) {
        self.flush().draw_geometry(geometry);
    }
}

impl renderer::Headless for Renderer {
    async fn new(font: Font, size: Pixels, backend: Option<&str>) -> Option<Self> {
        NativeRenderer::new(font, size, backend)
            .await
            .map(Self::wrap)
    }

    fn name(&self) -> String {
        self.inner.name()
    }

    fn screenshot(&mut self, size: Size<u32>, scale_factor: f32, background: Color) -> Vec<u8> {
        self.flush().screenshot(size, scale_factor, background)
    }
}

type NativeCompositor = <NativeRenderer as compositor::Default>::Compositor;

pub struct Compositor(NativeCompositor);

impl compositor::Default for Renderer {
    type Compositor = Compositor;
}

impl graphics::Compositor for Compositor {
    type Renderer = Renderer;
    type Surface = <NativeCompositor as graphics::Compositor>::Surface;

    async fn with_backend(
        settings: graphics::Settings,
        display: impl compositor::Display + Clone,
        window: impl compositor::Window + Clone,
        shell: graphics::Shell,
        backend: Option<&str>,
    ) -> Result<Self, graphics::Error> {
        let mut backend = backend;
        if backend.is_none()
            && std::env::var_os("ICED_BACKEND").is_none_or(|value| value.is_empty())
            && let Some(avoid) = AVOID_ADAPTER.get()
        {
            use wgpu::Backends;

            let enabled = wgpu::Instance::enabled_backend_features()
                & Backends::from_env().unwrap_or(Backends::all());
            let mut gpu = iced_wgpu::Settings::from(settings);
            if let Some(mode) = iced_wgpu::settings::present_mode_from_env() {
                gpu.present_mode = mode;
            }

            // 只探测当前候选。Windows 优先 DX12，Linux 没有 DX12，直接从 Vulkan 开始。
            for candidate in [Backends::DX12, Backends::VULKAN, Backends::GL] {
                if !enabled.contains(candidate) || !supported(candidate, avoid).await {
                    continue;
                }
                gpu.backends = candidate;
                if let Ok(compositor) =
                    iced_wgpu::window::Compositor::request(gpu, Some(window.clone()), shell.clone())
                        .await
                {
                    return Ok(Self(NativeCompositor::Primary(compositor)));
                }
            }
            backend = Some("tiny-skia");
        }
        NativeCompositor::with_backend(settings, display, window, shell, backend)
            .await
            .map(Self)
    }

    fn create_renderer(&self) -> Renderer {
        Renderer::wrap(self.0.create_renderer())
    }

    fn create_surface<W: compositor::Window + Clone>(
        &mut self,
        window: W,
        width: u32,
        height: u32,
    ) -> Self::Surface {
        self.0.create_surface(window, width, height)
    }

    fn configure_surface(&mut self, surface: &mut Self::Surface, width: u32, height: u32) {
        self.0.configure_surface(surface, width, height);
    }

    fn information(&self) -> compositor::Information {
        self.0.information()
    }

    fn load_font(&mut self, font: Cow<'static, [u8]>) {
        self.0.load_font(font);
    }

    fn present(
        &mut self,
        renderer: &mut Renderer,
        surface: &mut Self::Surface,
        viewport: &graphics::Viewport,
        background: Color,
        on_pre_present: impl FnOnce(),
    ) -> Result<(), compositor::SurfaceError> {
        self.0.present(
            renderer.flush(),
            surface,
            viewport,
            background,
            on_pre_present,
        )
    }

    fn screenshot(
        &mut self,
        renderer: &mut Renderer,
        viewport: &graphics::Viewport,
        background: Color,
    ) -> Vec<u8> {
        self.0.screenshot(renderer.flush(), viewport, background)
    }
}
