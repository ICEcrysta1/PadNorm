//! SVG 图示的矢量选区、命中检测、纹理、光效和引线。

mod flow;
mod geometry;
mod glow;
mod hit;
pub mod leader;
mod shape;
mod texture;

pub use flow::AnimationStatus;
pub use geometry::SvgError;
pub use geometry::SvgGeometry;
pub use shape::HorizontalHalf;
pub use shape::SvgRegion;
pub use shape::SvgShape;
pub use texture::SvgImage;
pub use texture::SvgStyle;
