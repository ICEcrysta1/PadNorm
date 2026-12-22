//! 解析 SVG，测量变换后的可见内容范围。

use std::error::Error;
use std::fmt;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;

use resvg::tiny_skia;
use resvg::usvg;

use super::glow::FlowMap;
use super::glow::GlowMask;
use super::texture::Textures;
use crate::layout::Point;
use crate::layout::Rectangle;
use crate::layout::Size;

/// SVG 解析、可见范围和矢量选区错误，宿主可据此提供本地化提示。
#[derive(Debug)]
pub enum SvgError {
    Parse(usvg::Error),
    MeasurementBuffer,
    Empty,
    MissingElement(String),
    MissingPath,
    HitRegion,
    InvalidTransform,
    NonVector,
    InvalidTextureSize,
}

impl fmt::Display for SvgError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse(error) => fmt::Display::fmt(error, formatter),
            Self::MeasurementBuffer => formatter.write_str("无法创建 SVG 测量缓冲"),
            Self::Empty => formatter.write_str("SVG 没有可见内容"),
            Self::MissingElement(id) => write!(formatter, "SVG 找不到元素 {id}"),
            Self::MissingPath => formatter.write_str("SVG 选区不包含路径"),
            Self::HitRegion => formatter.write_str("无法创建 SVG 命中区域"),
            Self::InvalidTransform => formatter.write_str("SVG 路径变换无效"),
            Self::NonVector => formatter.write_str("SVG 选区必须是矢量路径"),
            Self::InvalidTextureSize => formatter.write_str("SVG 纹理尺寸超出支持范围"),
        }
    }
}

impl Error for SvgError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Parse(error) => Some(error),
            _ => None,
        }
    }
}

/// 从 SVG 解析的几何信息和按显示宽度复用的纹理。
///
/// 发光沿 SVG 可见轮廓计算，通过颜色和透明度组合所需效果。
/// SVG 解析和栅格化可以放在后台，视图重建时复用解析后的几何。
///
/// ```
/// # use iced_controls::Element;
/// use iced_controls::graphics::{SvgError, SvgGeometry, SvgStyle};
/// use iced_controls::layout::Size;
/// use iced_controls::style::Color;
///
/// fn preview(svg: &[u8], width: f32) -> Result<Element<'static, ()>, SvgError> {
///     let geometry = SvgGeometry::from_svg(svg)?;
///     let size = Size::new(width, width * geometry.bounds.height / geometry.bounds.width);
///     let style = SvgStyle {
///         outer_glow: Color::from_rgb8(65, 100, 255),
///         inner_glow: Color::from_rgb8(110, 160, 255),
///         flow: Color::WHITE,
///         ..SvgStyle::default()
///     };
///     Ok(geometry.prepare(style, width, None)?.view(size))
/// }
/// ```
pub struct SvgGeometry {
    pub bounds: Rectangle,
    pub(super) tree: usvg::Tree,
    pub(super) line_art: bool,
    pub(super) textures: Mutex<Textures>,
    pub(super) flow: OnceLock<(Arc<FlowMap>, Arc<GlowMask>)>,
}

impl SvgGeometry {
    /// 解析 SVG，保留原始颜色、透明度和绘制效果。
    pub fn from_svg(bytes: &[u8]) -> Result<Self, SvgError> {
        Self::parse(bytes, false)
    }

    /// 将矢量填充和描边渲染成单色线稿，描边宽度采用逻辑像素。
    pub fn from_line_art(bytes: &[u8]) -> Result<Self, SvgError> {
        Self::parse(bytes, true)
    }

    fn parse(bytes: &[u8], line_art: bool) -> Result<Self, SvgError> {
        let mut options = usvg::Options::default();
        if !line_art {
            static FONTS: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
            options.fontdb = FONTS
                .get_or_init(|| {
                    let mut fonts = usvg::fontdb::Database::new();
                    fonts.load_system_fonts();
                    Arc::new(fonts)
                })
                .clone();
        }
        let tree = usvg::Tree::from_data(bytes, &options).map_err(SvgError::Parse)?;
        let size = Size::new(tree.size().width(), tree.size().height());
        // 用有界精度栅格测量实际可见范围；显示纹理在页面需要时生成。
        let scale = (2048.0 / size.width.max(size.height)).min(2.0);
        let width = (size.width * scale).ceil() as u32 + 8;
        let height = (size.height * scale).ceil() as u32 + 8;
        let mut pixmap =
            tiny_skia::Pixmap::new(width, height).ok_or(SvgError::MeasurementBuffer)?;
        let transform = tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, 4.0, 4.0);
        resvg::render(&tree, transform, &mut pixmap.as_mut());
        let mut bounds = (width, height, 0, 0);
        for (index, pixel) in pixmap.pixels().iter().enumerate() {
            if pixel.alpha() > 0 {
                let x = index as u32 % width;
                let y = index as u32 / width;
                bounds.0 = bounds.0.min(x);
                bounds.1 = bounds.1.min(y);
                bounds.2 = bounds.2.max(x + 1);
                bounds.3 = bounds.3.max(y + 1);
            }
        }
        if bounds.0 >= bounds.2 || bounds.1 >= bounds.3 {
            return Err(SvgError::Empty);
        }
        let bounds = Rectangle::new(
            Point::new(
                (bounds.0 as f32 - 4.0) / scale,
                (bounds.1 as f32 - 4.0) / scale,
            ),
            Size::new(
                (bounds.2 - bounds.0) as f32 / scale,
                (bounds.3 - bounds.1) as f32 / scale,
            ),
        );
        Ok(Self {
            bounds,
            tree,
            line_art,
            textures: Mutex::new(Textures::default()),
            flow: OnceLock::new(),
        })
    }
}
