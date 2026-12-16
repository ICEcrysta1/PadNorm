//! 从 SVG 提取可见范围与命中轮廓，显示纹理按所需清晰度生成并复用。

use std::collections::VecDeque;
use std::error::Error;
use std::fmt;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::Duration;

use resvg::tiny_skia;
use resvg::usvg;
use serde::Deserialize;

use super::flow::AnimationStatus;
use super::flow::FlowProgram;
use super::flow::HighlightPatch;
use super::flow::RESIDENT_VARIANTS;
use super::flow::promote;
use super::glow::FlowMap;
use super::glow::GlowMask;
use super::glow::INNER_BLUR_RADII;
use super::glow::outer_blur_field;
use super::glow::render_inner_glow;
use super::glow::silhouette;
use super::graphic::TEXTURE_SCALE;
use super::graphic::rgba_handle;
use super::leader::Side;
use crate::Element;
use crate::interaction::Clipboard;
use crate::interaction::Event;
use crate::interaction::Shell;
use crate::interaction::mouse;
use crate::layout::Length;
use crate::layout::Point;
use crate::layout::Rectangle;
use crate::layout::Size;
use crate::render::Layout;
use crate::render::Renderer;
use crate::render::Widget;
use crate::render::image;
use crate::render::layout;
use crate::render::renderer;
use crate::render::widget::Tree;
use crate::style::Color;
use crate::style::Theme;

/// SVG 四周容纳外发光的留白，单位为逻辑像素。
pub(super) const IMAGE_PADDING: f32 = 42.0;
/// 命中蒙版四周的留白，单位为 SVG 坐标。
const HIT_PADDING: f32 = 3.0;
/// 选中轮廓的局部视口留白，单位为界面逻辑像素，需覆盖描边和抗锯齿边缘。
const OUTLINE_PADDING: f32 = 3.0;
/// 单色线稿及选中轮廓的描边宽度，单位为逻辑像素。
const OUTLINE_WIDTH: f32 = 1.25;
/// 剪影、外发光宽度和相位使用相同的参考尺寸。
const FLOW_MAP_WIDTH: f32 = 320.0;
const MAX_TEXTURE_DIMENSION: u32 = 8192;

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

/// 设置光效和选区颜色。透明的颜色关闭对应效果。
#[derive(Clone, Copy)]
pub struct SvgStyle {
    /// 估算发光衰减所用的背景色。
    pub background: Color,
    pub outer_glow: Color,
    /// 照亮 SVG 可见内容的内缘。
    pub inner_glow: Color,
    pub flow: Color,
    /// 绕轮廓一圈的时间，零表示固定在起点。
    pub flow_period: Duration,
    /// 亮度变化的周期，零表示保持常亮。
    pub breath_period: Duration,
    /// 仅用于 `SvgGeometry::from_line_art`。
    pub foreground: Color,
    /// 选区底色，绘制在原有线稿和符号下方。
    pub selection_fill: Color,
    /// 矢量选区的附加描边颜色。
    pub selection_outline: Color,
    /// 只照亮所选矢量区域的内缘。
    pub selection_glow: Color,
}

impl Default for SvgStyle {
    fn default() -> Self {
        Self {
            background: Color::BLACK,
            outer_glow: Color::TRANSPARENT,
            inner_glow: Color::TRANSPARENT,
            flow: Color::TRANSPARENT,
            flow_period: Duration::from_millis(15_000),
            breath_period: Duration::from_millis(4_000),
            foreground: Color::WHITE,
            selection_fill: Color::TRANSPARENT,
            selection_outline: Color::TRANSPARENT,
            selection_glow: Color::TRANSPARENT,
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HorizontalHalf {
    Left,
    Right,
}

/// 在元素自身的坐标系中划分左右半区或四个方向，分界线不属于可见轮廓。
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SvgRegion {
    Half(HorizontalHalf),
    Sector(Side),
}

pub struct SvgGeometry {
    pub bounds: Rectangle,
    tree: usvg::Tree,
    line_art: bool,
    textures: Mutex<Textures>,
    flow: OnceLock<(Arc<FlowMap>, Arc<GlowMask>)>,
}

#[derive(Default)]
struct Textures {
    base: VecDeque<BaseTexture>,
    highlights: VecDeque<SelectedTexture>,
}

struct BaseTexture {
    width: f32,
    foreground: [u8; 3],
    inner_glow: Option<(Color, Color)>,
    image: image::Handle,
}

struct SelectedTexture {
    base: image::Id,
    shape: Arc<SvgShape>,
    colors: HighlightColors,
    patch: HighlightPatch,
}

#[derive(Clone, Copy, PartialEq)]
struct HighlightColors {
    fill: Color,
    outline: Color,
    background: Color,
    glow: Color,
}

impl HighlightColors {
    fn current(style: SvgStyle) -> Self {
        Self {
            fill: style.selection_fill,
            outline: style.selection_outline,
            background: style.background,
            glow: style.selection_glow,
        }
    }
}

struct RegionClip {
    region: SvgRegion,
    local: tiny_skia::Rect,
    to_svg: tiny_skia::Transform,
    to_local: tiny_skia::Transform,
}

impl RegionClip {
    fn center(&self) -> Point {
        Point::new(
            self.local.x() + self.local.width() * 0.5,
            self.local.y() + self.local.height() * 0.5,
        )
    }

    fn contains(&self, point: Point) -> bool {
        let mut local = tiny_skia::Point::from_xy(point.x, point.y);
        self.to_local.map_point(&mut local);
        let delta = Point::new(local.x, local.y) - self.center();
        match self.region {
            SvgRegion::Half(HorizontalHalf::Left) => delta.x < 0.0,
            SvgRegion::Half(HorizontalHalf::Right) => delta.x >= 0.0,
            // 对角线归水平方向，正中心归右，保证分界处仅命中一个区域。
            SvgRegion::Sector(Side::Top) => -delta.y > delta.x.abs(),
            SvgRegion::Sector(Side::Bottom) => delta.y > delta.x.abs(),
            SvgRegion::Sector(Side::Left) => delta.x < 0.0 && -delta.x >= delta.y.abs(),
            SvgRegion::Sector(Side::Right) => delta.x >= delta.y.abs(),
        }
    }

    // 留白只向外扩张。先对完整轮廓计算内发光，再裁出选区，避免分界线上出现描边或光晕。
    fn path(&self, padding: f32) -> Option<tiny_skia::Path> {
        let t = self.to_local;
        let local = self
            .local
            .outset(padding * t.sx.hypot(t.kx), padding * t.ky.hypot(t.sy))?;
        let center = self.center();
        match self.region {
            SvgRegion::Half(side) => {
                let (left, right) = match side {
                    HorizontalHalf::Left => (local.left(), center.x),
                    HorizontalHalf::Right => (center.x, local.right()),
                };
                Some(tiny_skia::PathBuilder::from_rect(
                    tiny_skia::Rect::from_ltrb(left, local.top(), right, local.bottom())?,
                ))
            }
            SvgRegion::Sector(side) => {
                let radius = local.width().max(local.height()) * 0.5;
                let mut path = tiny_skia::PathBuilder::new();
                path.move_to(center.x, center.y);
                for y in [-radius, radius] {
                    let corner = side.world(Point::new(radius, y));
                    path.line_to(center.x + corner.x, center.y + corner.y);
                }
                path.close();
                path.finish()
            }
        }
    }

    fn bounds(&self, padding: f32) -> Option<Rectangle> {
        let rect = self.path(padding)?.bounds().transform(self.to_svg)?;
        Some(Rectangle::new(
            Point::new(rect.x(), rect.y()),
            Size::new(rect.width(), rect.height()),
        ))
    }
}

/// 同一份 SVG 路径同时决定选中轮廓与鼠标命中区域。
pub struct SvgShape {
    paths: Vec<tiny_skia::Path>,
    nested: Vec<tiny_skia::Path>,
    bounds: Rectangle,
    mask: tiny_skia::Mask,
    fill_mask: tiny_skia::Mask,
    clip: Option<RegionClip>,
}

#[derive(Clone)]
pub struct SvgImage(FlowProgram);

impl SvgImage {
    /// 当前图像在给定显示宽度下的单侧发光留白。
    pub fn display_padding(&self, width: f32) -> f32 {
        let reference = self.0.mask.width as f32 / TEXTURE_SCALE - 2.0 * IMAGE_PADDING;
        IMAGE_PADDING * width / reference
    }

    /// 缩放后选区描边向轮廓外扩出的逻辑像素。
    pub fn outline_half_width(width: f32, raster_width: f32) -> f32 {
        OUTLINE_WIDTH * 0.5 * width / raster_width
    }

    /// 显示已准备的 SVG，`size` 是不含发光留白的可见内容尺寸。
    pub fn view<'a, Message: 'a>(&self, size: Size) -> Element<'a, Message> {
        self.view_with_animation(size, None)
    }

    /// 宿主可提供后台与拖动状态，供流光计时读取。
    pub fn view_with_animation<'a, Message: 'a>(
        &self,
        size: Size,
        status: Option<fn() -> AnimationStatus>,
    ) -> Element<'a, Message> {
        let padding = 2.0 * self.display_padding(size.width);
        let full = Size::new(size.width + padding, size.height + padding);
        let mut program = self.0.clone();
        program.full_width = Some(full.width);
        program.animation_status = status;
        program.view(full)
    }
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

    fn raster(&self, width: f32) -> Result<(u32, u32, tiny_skia::Transform), SvgError> {
        if !width.is_finite() || width < 1.0 {
            return Err(SvgError::InvalidTextureSize);
        }
        let scale = width / self.bounds.width;
        let pixels = ((width + 2.0 * IMAGE_PADDING) * TEXTURE_SCALE).ceil() as u32;
        let height =
            ((self.bounds.height * scale + 2.0 * IMAGE_PADDING) * TEXTURE_SCALE).ceil() as u32;
        if pixels > MAX_TEXTURE_DIMENSION || height > MAX_TEXTURE_DIMENSION {
            return Err(SvgError::InvalidTextureSize);
        }
        let transform = tiny_skia::Transform::from_row(
            scale * TEXTURE_SCALE,
            0.0,
            0.0,
            scale * TEXTURE_SCALE,
            (IMAGE_PADDING - self.bounds.x * scale) * TEXTURE_SCALE,
            (IMAGE_PADDING - self.bounds.y * scale) * TEXTURE_SCALE,
        );
        Ok((pixels, height, transform))
    }

    fn artwork(
        &self,
        (pixels, height, transform): (u32, u32, tiny_skia::Transform),
        foreground: [u8; 3],
    ) -> tiny_skia::Pixmap {
        #[expect(clippy::expect_used, reason = "栅格尺寸已校验且保留正的边距")]
        let mut pixmap = tiny_skia::Pixmap::new(pixels, height).expect("SVG 纹理尺寸必须有效");
        if self.line_art {
            render_fixed_strokes(self.tree.root(), transform, &mut pixmap, foreground);
        } else {
            resvg::render(&self.tree, transform, &mut pixmap.as_mut());
        }
        pixmap
    }

    /// 多张图分摊缓存时，只保留仍在显示的底图和对应的高亮。
    pub fn retain_image(&self, image: &SvgImage) {
        if let Ok(mut textures) = self.textures.lock() {
            textures
                .base
                .retain(|base| base.image.id() == image.0.image.id());
            textures.highlights.retain(|entry| {
                image
                    .0
                    .highlight
                    .as_ref()
                    .is_some_and(|patch| entry.patch.image.id() == patch.image.id())
            });
        }
    }

    /// 准备指定宽度的纹理和选区。多次调用会复用相同尺寸的底图和流光参考场，可在后台执行。
    pub fn prepare(
        &self,
        style: SvgStyle,
        width: f32,
        selected: Option<&Arc<SvgShape>>,
    ) -> Result<SvgImage, SvgError> {
        let raster = self.raster(width)?;
        let max_content = MAX_TEXTURE_DIMENSION as f32 / TEXTURE_SCALE - 2.0 * IMAGE_PADDING - 1.0;
        let flow_width = FLOW_MAP_WIDTH.min(max_content / self.bounds.height * self.bounds.width);
        let flow_raster = self.raster(flow_width.floor())?;
        #[expect(
            clippy::expect_used,
            reason = "持锁渲染失败后不复用部分初始化的纹理缓存"
        )]
        let mut textures = self.textures.lock().expect("SVG 纹理缓存锁未中毒");
        let [r, g, b, _] = style.foreground.into_rgba8();
        let foreground = if self.line_art { [r, g, b] } else { [0; 3] };
        let inner_glow = (style.inner_glow.a > 0.0).then_some((style.background, style.inner_glow));
        if !promote(&mut textures.base, |base| {
            base.width == width && base.foreground == foreground && base.inner_glow == inner_glow
        }) {
            let mut artwork = self.artwork(raster, foreground);
            if let Some((background, color)) = inner_glow {
                let mut mask =
                    tiny_skia::Mask::from_pixmap(artwork.as_ref(), tiny_skia::MaskType::Alpha);
                // 原图透明度由合成保留，模糊只按形状覆盖率计算距离。
                for alpha in mask.data_mut() {
                    *alpha = if *alpha == 0 { 0 } else { 255 };
                }
                let overlay = render_inner_glow(&mask, background, color);
                artwork.draw_pixmap(
                    0,
                    0,
                    overlay.as_ref(),
                    &tiny_skia::PixmapPaint {
                        blend_mode: tiny_skia::BlendMode::SourceAtop,
                        ..Default::default()
                    },
                    tiny_skia::Transform::identity(),
                    None,
                );
            }
            textures.base.push_front(BaseTexture {
                width,
                foreground,
                inner_glow,
                image: rgba_handle(artwork.width(), artwork.height(), artwork.take()),
            });
            textures.base.truncate(RESIDENT_VARIANTS);
        }
        #[expect(clippy::expect_used, reason = "基础纹理已插入或移动到缓存首位")]
        let base = textures.base.front().expect("基础纹理已生成或移到缓存首位");
        let image = base.image.clone();
        let colors = HighlightColors::current(style);
        let patch = selected
            .filter(|_| colors.fill.a > 0.0 || colors.glow.a > 0.0 || colors.outline.a > 0.0)
            .and_then(|shape| {
                if !promote(&mut textures.highlights, |entry| {
                    entry.base == image.id()
                        && Arc::ptr_eq(&entry.shape, shape)
                        && entry.colors == colors
                }) {
                    let image::Handle::Rgba {
                        width: w,
                        height: h,
                        pixels,
                        ..
                    } = &image
                    else {
                        unreachable!("SVG 底图必须是已解码 RGBA");
                    };
                    // 淡底色和内发光放在线稿下，选中的外轮廓最后描边。
                    let blend = if self.line_art {
                        tiny_skia::BlendMode::DestinationOver
                    } else {
                        tiny_skia::BlendMode::SourceOver
                    };
                    let artwork = tiny_skia::PixmapRef::from_bytes(pixels, *w, *h)?;
                    let render = |colors| {
                        let (origin, patch) = shape.raster_highlight(
                            width / self.bounds.width,
                            raster.2,
                            artwork,
                            colors,
                            blend,
                        )?;
                        Some((
                            origin,
                            rgba_handle(patch.width(), patch.height(), patch.take()),
                        ))
                    };
                    // 缓存有光和无光的选区，呼吸时只改变内发光，底色和描边保持不变。
                    let (origin, lit) = render(colors)?;
                    let unlit = if colors.glow.a > 0.0 {
                        render(HighlightColors {
                            glow: Color::TRANSPARENT,
                            ..colors
                        })?
                        .1
                    } else {
                        lit.clone()
                    };
                    textures.highlights.push_front(SelectedTexture {
                        base: image.id(),
                        shape: shape.clone(),
                        colors,
                        patch: HighlightPatch {
                            origin,
                            image: lit,
                            unlit,
                        },
                    });
                    textures.highlights.truncate(RESIDENT_VARIANTS);
                }
                #[expect(clippy::expect_used, reason = "本次高亮已插入或移动到缓存首位")]
                let highlight = textures
                    .highlights
                    .front()
                    .expect("选区高亮已生成或移到缓存首位");
                Some(highlight.patch.clone())
            });
        drop(textures);
        let (map, mask) = self.flow.get_or_init(|| {
            let artwork = self.artwork(flow_raster, [255; 3]);
            let mask = if self.line_art {
                silhouette(&artwork)
            } else {
                GlowMask::from_alpha(&artwork)
            };
            let field = outer_blur_field(&mask);
            let map = FlowMap::new(&field, (mask.width, mask.height));
            (Arc::new(map), Arc::new(mask))
        });
        Ok(SvgImage(FlowProgram {
            map: map.clone(),
            mask: mask.clone(),
            image,
            style,
            highlight: patch,
            full_width: None,
            animation_status: None,
        }))
    }

    pub fn shape(
        &self,
        ids: &[String],
        region: Option<SvgRegion>,
    ) -> Result<Option<Arc<SvgShape>>, SvgError> {
        if ids.is_empty() {
            return Ok(None);
        }
        let mut paths = Vec::new();
        let mut element = None;
        for id in ids {
            let node = self
                .tree
                .node_by_id(id)
                .ok_or_else(|| SvgError::MissingElement(id.clone()))?;
            if ids.len() == 1 {
                element = Some(node);
            }
            collect_paths(node, &mut paths)?;
        }
        let first = paths.first().ok_or(SvgError::MissingPath)?.bounds();
        let mut bounds = Rectangle::new(
            Point::new(first.x(), first.y()),
            Size::new(first.width(), first.height()),
        );
        for path in &paths[1..] {
            let rect = path.bounds();
            bounds = bounds.union(&Rectangle::new(
                Point::new(rect.x(), rect.y()),
                Size::new(rect.width(), rect.height()),
            ));
        }
        let clip = if let Some(region) = region {
            // 单个元素沿自身坐标切分，多个独立元素共用画布坐标。
            let (to_svg, local) = match element {
                Some(node) => (node.abs_transform(), node.bounding_box()),
                None => (
                    tiny_skia::Transform::identity(),
                    tiny_skia::Rect::from_xywh(bounds.x, bounds.y, bounds.width, bounds.height)
                        .ok_or(SvgError::HitRegion)?,
                ),
            };
            let clip = RegionClip {
                region,
                local,
                to_svg,
                to_local: to_svg.invert().ok_or(SvgError::InvalidTransform)?,
            };
            bounds = clip.bounds(HIT_PADDING).ok_or(SvgError::HitRegion)?;
            Some(clip)
        } else {
            bounds = Rectangle::new(
                Point::new(bounds.x.floor(), bounds.y.floor()),
                Size::new(bounds.width.ceil(), bounds.height.ceil()),
            )
            .expand(HIT_PADDING);
            None
        };
        let width = (bounds.width * 2.0).ceil() as u32;
        let height = (bounds.height * 2.0).ceil() as u32;
        if width > MAX_TEXTURE_DIMENSION || height > MAX_TEXTURE_DIMENSION {
            return Err(SvgError::HitRegion);
        }
        let mut fill_mask = tiny_skia::Mask::new(width, height).ok_or(SvgError::HitRegion)?;
        let transform =
            tiny_skia::Transform::from_row(2.0, 0.0, 0.0, 2.0, -bounds.x * 2.0, -bounds.y * 2.0);
        for path in &paths {
            fill_mask.fill_path(path, tiny_skia::FillRule::EvenOdd, true, transform);
        }
        let mut shape = SvgShape {
            paths,
            nested: Vec::new(),
            bounds,
            mask: tiny_skia::Mask::new(width, height).ok_or(SvgError::HitRegion)?,
            fill_mask,
            clip,
        };
        // 先借用命中蒙版检查嵌套轮廓，再从原始填充区域扩张命中范围。
        if self.line_art {
            shape.collect_nested(self.tree.root(), transform);
        }
        shape
            .mask
            .data_mut()
            .copy_from_slice(shape.fill_mask.data());
        for path in &shape.paths {
            if let Some(outline) = path.stroke(
                &tiny_skia::Stroke {
                    width: 3.0,
                    ..Default::default()
                },
                2.0,
            ) {
                shape
                    .mask
                    .fill_path(&outline, tiny_skia::FillRule::Winding, true, transform);
            }
        }
        Ok(Some(Arc::new(shape)))
    }
}

fn render_fixed_strokes(
    group: &usvg::Group,
    transform: tiny_skia::Transform,
    pixmap: &mut tiny_skia::Pixmap,
    foreground: [u8; 3],
) {
    let [red, green, blue] = foreground;
    for node in group.children() {
        match node {
            usvg::Node::Group(group) => render_fixed_strokes(group, transform, pixmap, foreground),
            usvg::Node::Path(path) if path.is_visible() => {
                let Some(transformed) = path
                    .data()
                    .clone()
                    .transform(path.abs_transform())
                    .and_then(|path| path.transform(transform))
                else {
                    continue;
                };
                let mut paint = tiny_skia::Paint::default();
                if let Some(fill) = path.fill() {
                    paint.set_color_rgba8(red, green, blue, fill.opacity().to_u8());
                    let rule = match fill.rule() {
                        usvg::FillRule::NonZero => tiny_skia::FillRule::Winding,
                        usvg::FillRule::EvenOdd => tiny_skia::FillRule::EvenOdd,
                    };
                    pixmap.fill_path(
                        &transformed,
                        &paint,
                        rule,
                        tiny_skia::Transform::identity(),
                        None,
                    );
                }
                if let Some(stroke) = path.stroke() {
                    paint.set_color_rgba8(red, green, blue, stroke.opacity().to_u8());
                    let mut stroke = stroke.to_tiny_skia();
                    stroke.width = OUTLINE_WIDTH * TEXTURE_SCALE;
                    stroke.line_join = tiny_skia::LineJoin::Round;
                    stroke.line_cap = tiny_skia::LineCap::Round;
                    pixmap.stroke_path(
                        &transformed,
                        &paint,
                        &stroke,
                        tiny_skia::Transform::identity(),
                        None,
                    );
                }
            }
            _ => {}
        }
    }
}

fn collect_paths(node: &usvg::Node, paths: &mut Vec<tiny_skia::Path>) -> Result<(), SvgError> {
    match node {
        usvg::Node::Path(path) => paths.push(
            path.data()
                .clone()
                .transform(path.abs_transform())
                .ok_or(SvgError::InvalidTransform)?,
        ),
        usvg::Node::Group(group) => {
            for child in group.children() {
                collect_paths(child, paths)?;
            }
        }
        _ => return Err(SvgError::NonVector),
    }
    Ok(())
}

impl SvgShape {
    // 仅在解析线稿时判断嵌套。包围盒筛选后用实际填充区域排除相交的轮廓。
    fn collect_nested(&mut self, group: &usvg::Group, transform: tiny_skia::Transform) {
        for node in group.children() {
            match node {
                usvg::Node::Group(group) => self.collect_nested(group, transform),
                usvg::Node::Path(path) if path.is_visible() => {
                    let bounds = path.abs_bounding_box();
                    if !self.paths.iter().any(|outer| {
                        let r = outer.bounds();
                        bounds.left() > r.left()
                            && bounds.right() < r.right()
                            && bounds.top() > r.top()
                            && bounds.bottom() < r.bottom()
                    }) || !matches!(
                        path.data().segments().last(),
                        Some(tiny_skia::PathSegment::Close)
                    ) {
                        continue;
                    }
                    let Some(inner) = path.data().clone().transform(path.abs_transform()) else {
                        continue;
                    };
                    let coverage = &mut self.mask;
                    coverage.clear();
                    coverage.fill_path(&inner, tiny_skia::FillRule::EvenOdd, true, transform);
                    if coverage
                        .data()
                        .iter()
                        .zip(self.fill_mask.data())
                        .all(|(&inside, &outer)| inside == 0 || outer == 255)
                    {
                        self.nested.push(inner);
                    }
                }
                _ => {}
            }
        }
    }

    /// 局部高亮沿用底图的像素网格。
    fn raster_highlight(
        &self,
        scale: f32,
        transform: tiny_skia::Transform,
        artwork: tiny_skia::PixmapRef<'_>,
        colors: HighlightColors,
        blend_mode: tiny_skia::BlendMode,
    ) -> Option<([u32; 2], tiny_skia::Pixmap)> {
        let bounds = self.display_bounds(scale);
        // 跨过分区边界保留完整卷积邻域，不能先裁掉相邻轮廓再模糊。
        let padding = (INNER_BLUR_RADII.into_iter().sum::<usize>() + 1) as f32;
        let x = (bounds.x * transform.sx + transform.tx - padding)
            .floor()
            .max(0.0) as u32;
        let y = (bounds.y * transform.sy + transform.ty - padding)
            .floor()
            .max(0.0) as u32;
        let right = ((bounds.x + bounds.width) * transform.sx + transform.tx + padding)
            .ceil()
            .min(artwork.width() as f32) as u32;
        let bottom = ((bounds.y + bounds.height) * transform.sy + transform.ty + padding)
            .ceil()
            .min(artwork.height() as f32) as u32;
        let region =
            tiny_skia::IntRect::from_ltrb(x as i32, y as i32, right as i32, bottom as i32)?;
        let mut patch = artwork.clone_rect(region)?;
        let mut local = transform;
        local.tx -= x as f32;
        local.ty -= y as f32;
        #[expect(clippy::expect_used, reason = "选区已按轮廓解析并映射到底图的像素网格")]
        let mut mask = tiny_skia::Mask::new(right - x, bottom - y)
            .expect("高亮区域必须在栅格中形成有效的遮罩尺寸");
        for path in &self.paths {
            mask.fill_path(path, tiny_skia::FillRule::EvenOdd, true, local);
        }
        let mut glow = if colors.glow.a > 0.0 {
            render_inner_glow(&mask, colors.background, colors.glow)
        } else {
            tiny_skia::Pixmap::new(mask.width(), mask.height())?
        };
        if colors.fill.a > 0.0 {
            let mut paint = tiny_skia::Paint {
                blend_mode: tiny_skia::BlendMode::DestinationOver,
                ..Default::default()
            };
            let [r, g, b, a] = colors.fill.into_rgba8();
            paint.set_color_rgba8(r, g, b, a);
            glow.fill_rect(
                tiny_skia::Rect::from_xywh(0.0, 0.0, mask.width() as f32, mask.height() as f32)?,
                &paint,
                tiny_skia::Transform::identity(),
                Some(&mask),
            );
        }
        // 卷积完成后再挖掉嵌套区域，避免沿内层轮廓多生成一圈内发光。
        if !self.nested.is_empty() {
            let clear = tiny_skia::Paint {
                blend_mode: tiny_skia::BlendMode::Clear,
                ..Default::default()
            };
            for path in &self.nested {
                glow.fill_path(path, &clear, tiny_skia::FillRule::EvenOdd, local, None);
            }
        }
        let clip = if let Some(region) = &self.clip {
            #[expect(clippy::expect_used, reason = "分区裁剪复用已构建遮罩的宽高")]
            let mut clip = tiny_skia::Mask::new(mask.width(), mask.height())
                .expect("分区裁剪遮罩复用已校验的高亮遮罩尺寸");
            clip.fill_path(
                &region.path(HIT_PADDING + OUTLINE_PADDING / scale)?,
                tiny_skia::FillRule::Winding,
                true,
                local.pre_concat(region.to_svg),
            );
            Some(clip)
        } else {
            None
        };
        patch.draw_pixmap(
            0,
            0,
            glow.as_ref(),
            &tiny_skia::PixmapPaint {
                blend_mode,
                ..Default::default()
            },
            tiny_skia::Transform::identity(),
            clip.as_ref(),
        );
        if colors.outline.a > 0.0 {
            let mut paint = tiny_skia::Paint::default();
            let [r, g, b, alpha] = colors.outline.into_rgba8();
            paint.set_color_rgba8(r, g, b, alpha);
            let stroke = tiny_skia::Stroke {
                width: OUTLINE_WIDTH / scale,
                line_join: tiny_skia::LineJoin::Round,
                line_cap: tiny_skia::LineCap::Round,
                ..Default::default()
            };
            for path in &self.paths {
                if !self.nested.contains(path) {
                    patch.stroke_path(path, &paint, &stroke, local, clip.as_ref());
                }
            }
        }
        Some(([x, y], patch))
    }

    pub fn bounds(&self) -> Rectangle {
        self.bounds
    }

    pub fn display_bounds(&self, scale: f32) -> Rectangle {
        let padding = OUTLINE_PADDING / scale;
        self.clip
            .as_ref()
            .and_then(|clip| clip.bounds(HIT_PADDING + padding))
            .unwrap_or_else(|| self.bounds.expand(padding))
    }

    pub fn contains(&self, point: Point) -> bool {
        self.mask_coverage(point, &self.mask) > 0
    }

    /// 按填充覆盖率定位真实形状边缘，排除命中留白和抗锯齿外侧的低覆盖像素。
    pub fn contains_fill(&self, point: Point) -> bool {
        self.mask_coverage(point, &self.fill_mask) >= 128
    }

    fn mask_coverage(&self, point: Point, mask: &tiny_skia::Mask) -> u8 {
        if !self.bounds.contains(point)
            || point.x >= self.bounds.x + self.bounds.width
            || point.y >= self.bounds.y + self.bounds.height
            || self.clip.as_ref().is_some_and(|clip| !clip.contains(point))
        {
            return 0;
        }
        let x = ((point.x - self.bounds.x) * 2.0) as u32;
        let y = ((point.y - self.bounds.y) * 2.0) as u32;
        mask.data()[(y * mask.width() + x) as usize]
    }

    pub fn hit_area<'a, Message: Clone + 'a>(
        self: &Arc<Self>,
        viewport: Rectangle,
        size: Size,
        message: Option<Message>,
    ) -> Element<'a, Message> {
        Element::new(ShapeHit {
            shape: self.clone(),
            viewport,
            size,
            message,
        })
    }
}

struct ShapeHit<Message> {
    shape: Arc<SvgShape>,
    viewport: Rectangle,
    size: Size,
    message: Option<Message>,
}

impl<Message> ShapeHit<Message> {
    fn contains(&self, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle) -> bool {
        cursor
            .position()
            .filter(|point| viewport.contains(*point))
            .and_then(|_| cursor.position_in(layout.bounds()))
            .is_some_and(|point| {
                self.shape.contains(Point::new(
                    self.viewport.x + point.x * self.viewport.width / self.size.width,
                    self.viewport.y + point.y * self.viewport.height / self.size.height,
                ))
            })
    }
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for ShapeHit<Message> {
    fn size(&self) -> Size<Length> {
        Size::new(self.size.width.into(), self.size.height.into())
    }
    fn layout(&mut self, _: &mut Tree, _: &Renderer, _: &layout::Limits) -> layout::Node {
        layout::Node::new(self.size)
    }
    fn draw(
        &self,
        _: &Tree,
        _: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        _: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
    }
    fn update(
        &mut self,
        _: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if matches!(
            event,
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
        ) && self.contains(layout, cursor, viewport)
            && let Some(message) = &self.message
        {
            shell.publish(message.clone());
            shell.capture_event();
        }
    }
    fn mouse_interaction(
        &self,
        _: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        _: &Renderer,
    ) -> mouse::Interaction {
        if self.message.is_some() && self.contains(layout, cursor, viewport) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::None
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
#[path = "../../tests/src/graphics/svg_test.rs"]
mod tests;
