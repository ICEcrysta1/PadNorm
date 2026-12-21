//! SVG 与位图显示、SVG 几何、光效及配色扩散。
//!
//! 发光沿 SVG 可见轮廓计算，通过颜色和透明度组合所需效果。
//! SVG 解析和栅格化可以放在后台，视图重建时复用解析后的几何。
//!
//! ```
//! # use iced_controls::Element;
//! use iced_controls::graphics::{SvgError, SvgGeometry, SvgStyle};
//! use iced_controls::layout::Size;
//! use iced_controls::style::Color;
//!
//! fn preview(svg: &[u8], width: f32) -> Result<Element<'static, ()>, SvgError> {
//!     let geometry = SvgGeometry::from_svg(svg)?;
//!     let size = Size::new(width, width * geometry.bounds.height / geometry.bounds.width);
//!     let style = SvgStyle {
//!         outer_glow: Color::from_rgb8(65, 100, 255),
//!         inner_glow: Color::from_rgb8(110, 160, 255),
//!         flow: Color::WHITE,
//!         ..SvgStyle::default()
//!     };
//!     Ok(geometry.prepare(style, width, None)?.view(size))
//! }
//! ```

mod flow;
mod glow;
mod graphic;
pub mod leader;
mod reveal;
mod svg;

pub use flow::AnimationStatus;
pub use graphic::Arrow;
pub use graphic::Graphic;
pub use graphic::Icon;
pub use graphic::decode_png;
pub use graphic::embedded_svg;
pub use graphic::operation_icon;
pub use graphic::recolored_svg;
pub use reveal::theme_reveal;
pub use svg::HorizontalHalf;
pub use svg::SvgError;
pub use svg::SvgGeometry;
pub use svg::SvgImage;
pub use svg::SvgRegion;
pub use svg::SvgShape;
pub use svg::SvgStyle;
