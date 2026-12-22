//! SVG 底图、选区纹理和流光参考场的生成与复用。

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use resvg::tiny_skia;
use resvg::usvg;

use super::flow;
use super::flow::AnimationStatus;
use super::flow::RESIDENT_VARIANTS;
use super::flow::promote;
use super::geometry::SvgError;
use super::geometry::SvgGeometry;
use super::glow::FlowMap;
use super::glow::GlowMask;
use super::glow::outer_blur_field;
use super::glow::render_inner_glow;
use super::glow::silhouette;
use super::shape::HighlightColors;
use super::shape::SvgShape;
use crate::Element;
use crate::graphics::image::raster::TEXTURE_SCALE;
use crate::graphics::image::raster::rgba_handle;
use crate::layout::Size;
use crate::render::image;
use crate::style::Color;

/// SVG 四周容纳外发光的留白，单位为逻辑像素。
pub(super) const IMAGE_PADDING: f32 = 42.0;
/// 单色线稿及选中轮廓的描边宽度，单位为逻辑像素。
pub(super) const OUTLINE_WIDTH: f32 = 1.25;
/// 剪影、外发光宽度和相位使用相同的参考尺寸。
const FLOW_MAP_WIDTH: f32 = 320.0;
pub(super) const MAX_TEXTURE_DIMENSION: u32 = 8192;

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

#[derive(Default)]
pub(super) struct Textures {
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

#[derive(Clone, Debug)]
pub(super) struct HighlightPatch {
    pub(super) origin: [u32; 2],
    pub(super) image: image::Handle,
    pub(super) unlit: image::Handle,
}

#[derive(Clone)]
pub struct SvgImage {
    pub(super) map: Arc<FlowMap>,
    pub(super) mask: Arc<GlowMask>,
    // GPU 需要先对预乘颜色插值，再与外发光合成。
    pub(super) base: image::Handle,
    pub(super) style: SvgStyle,
    pub(super) highlight: Option<HighlightPatch>,
}

impl SvgImage {
    /// 当前图像在给定显示宽度下的单侧发光留白。
    pub fn display_padding(&self, width: f32) -> f32 {
        let reference = self.mask.width as f32 / TEXTURE_SCALE - 2.0 * IMAGE_PADDING;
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
        flow::view(self.clone(), full, status)
    }
}

impl SvgGeometry {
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
                .retain(|base| base.image.id() == image.base.id());
            textures.highlights.retain(|entry| {
                image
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
        Ok(SvgImage {
            map: map.clone(),
            mask: mask.clone(),
            base: image,
            style,
            highlight: patch,
        })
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

#[cfg(any(test, feature = "test-support"))]
#[path = "../../../tests/src/graphics/diagram/texture_test.rs"]
mod tests;
