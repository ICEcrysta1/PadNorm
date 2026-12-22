//! 自绘控件、图像和着色器使用的渲染器接口。

mod backend;
mod corners;
pub(crate) mod glyphs;
mod mesh_cache;
mod pipeline;

pub use backend::Renderer;
pub use backend::set_adapter_filter;
pub use backend::strip_outline;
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
pub(crate) use iced::widget::shader;
pub(crate) use pipeline::texture_pipeline;
pub(crate) use pipeline::upload_texture;
