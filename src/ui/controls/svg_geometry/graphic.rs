//! SVG 与 PNG 共用的图像控件，按显示尺寸缓存栅格结果。

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use iced_controls::Element;
use iced_controls::interaction::mouse;
use iced_controls::layout::ContentFit;
use iced_controls::layout::Length;
use iced_controls::layout::Point;
use iced_controls::layout::Rectangle;
use iced_controls::layout::Size;
use iced_controls::render::Layout;
use iced_controls::render::Renderer;
use iced_controls::render::Widget;
use iced_controls::render::image;
use iced_controls::render::layout;
use iced_controls::render::renderer;
use iced_controls::render::svg_renderer as svg;
use iced_controls::render::widget::Tree;
use iced_controls::render::widget::tree;
use iced_controls::style::Color;
use iced_controls::style::Theme;
use resvg::tiny_skia;
use resvg::usvg;

use crate::plugins::PngIcon;
use crate::ui::theme::Palette;

/// 保留亚像素边缘，并限制最终纹理采样的缩小倍率。
pub(super) const TEXTURE_SCALE: f32 = 2.0;

pub(in crate::ui) fn operation_icon(data: &'static [u8], size: u32, color: Color) -> Graphic {
    Graphic::square(embedded_svg(data), size)
        .color(color)
        .opacity(color.a)
}

pub(in crate::ui) fn embedded_svg(data: &'static [u8]) -> svg::Handle {
    cached_svg(data, None, || Cow::Borrowed(data))
}

/// 仅替换内置映射素材的中性前景，保留彩色符号。
pub(in crate::ui) fn mapping_svg(palette: Palette, source: &'static str) -> svg::Handle {
    let [red, green, blue, _] = palette.mapping_icon_foreground.into_rgba8();
    cached_svg(source.as_bytes(), Some([red, green, blue]), || {
        let color = format!("#{red:02x}{green:02x}{blue:02x}");
        Cow::Owned(
            source
                .replace("#FFFFFF", &color)
                .replace("#ffffff", &color)
                .replace("#EEF2F6", &color)
                .into_bytes(),
        )
    })
}

#[expect(
    clippy::disallowed_methods,
    reason = "按素材身份和当前前景色复用 SVG 句柄的统一入口"
)]
fn cached_svg(
    data: &'static [u8],
    foreground: Option<[u8; 3]>,
    render: impl FnOnce() -> Cow<'static, [u8]>,
) -> svg::Handle {
    type SvgHandles = HashMap<(*const u8, usize, bool), (Option<[u8; 3]>, svg::Handle)>;
    thread_local! {
        static HANDLES: RefCell<SvgHandles> = RefCell::default();
    }
    // 原版和换色版各留一份；换主题只替换换色版，避免积累旧调色板。
    let key = (data.as_ptr(), data.len(), foreground.is_some());
    HANDLES.with(|handles| {
        let mut handles = handles.borrow_mut();
        if let Some((previous, handle)) = handles.get(&key)
            && *previous == foreground
        {
            return handle.clone();
        }
        let handle = svg::Handle::from_memory(render());
        handles.insert(key, (foreground, handle.clone()));
        handle
    })
}

/// 由调用方所属缓存管理像素寿命，保留其渲染路径要求的像素格式。
#[expect(
    clippy::disallowed_methods,
    reason = "生成解码图片及渲染纹理句柄的统一入口"
)]
pub(super) fn rgba_handle(width: u32, height: u32, pixels: Vec<u8>) -> image::Handle {
    image::Handle::from_rgba(width, height, pixels)
}

/// 注册表和在线预览快照可共享解码后的素材，句柄跟随该素材的身份。
#[derive(Clone)]
pub(in crate::ui) struct PngHandle {
    asset: Arc<PngIcon>,
    pub(in crate::ui) handle: image::Handle,
}

impl PngHandle {
    pub(in crate::ui) fn reuse(asset: &Arc<PngIcon>, previous: Option<&Self>) -> Self {
        previous
            .filter(|cached| Arc::ptr_eq(&cached.asset, asset))
            .cloned()
            .unwrap_or_else(|| Self {
                asset: asset.clone(),
                handle: rgba_handle(asset.width, asset.height, asset.rgba.clone()),
            })
    }
}

#[derive(Clone)]
pub(in crate::ui) enum Icon {
    Svg(svg::Handle),
    Png(image::Handle),
}

impl From<svg::Handle> for Icon {
    fn from(handle: svg::Handle) -> Self {
        Self::Svg(handle)
    }
}

impl Icon {
    pub(in crate::ui) fn view<'a, Message: 'a>(
        self,
        size: u32,
        opacity: f32,
    ) -> Element<'a, Message> {
        Graphic::square(self, size).opacity(opacity).into()
    }

    fn matches(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Svg(a), Self::Svg(b)) => a.id() == b.id(),
            (Self::Png(a), Self::Png(b)) => a.id() == b.id(),
            _ => false,
        }
    }
}

pub(in crate::ui) struct Graphic {
    source: Icon,
    size: Size,
    color: Option<[u8; 3]>,
    opacity: f32,
}

impl Graphic {
    pub(in crate::ui) fn new(source: impl Into<Icon>, size: Size) -> Self {
        Self {
            source: source.into(),
            size,
            color: None,
            opacity: 1.0,
        }
    }

    pub(in crate::ui) fn square(source: impl Into<Icon>, size: u32) -> Self {
        Self::new(source, Size::new(size as f32, size as f32))
    }

    pub(in crate::ui) fn color(mut self, color: Color) -> Self {
        let [r, g, b, _] = color.into_rgba8();
        self.color = Some([r, g, b]);
        self
    }

    pub(in crate::ui) fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }

    fn rasterize(&self, size: Size) -> Option<(image::Handle, Size)> {
        if size.width <= 0.0 || size.height <= 0.0 {
            return None;
        }
        let texture_size = |size: Size| {
            (
                (size.width * TEXTURE_SCALE).ceil() as u32,
                (size.height * TEXTURE_SCALE).ceil() as u32,
            )
        };
        let (handle, fitted) = match &self.source {
            Icon::Svg(handle) => {
                let options = usvg::Options::default();
                let tree = match handle.data() {
                    svg::Data::Bytes(bytes) => usvg::Tree::from_data(bytes, &options).ok()?,
                    svg::Data::Path(path) => {
                        usvg::Tree::from_data(&crate::files::io::read_bytes(path).ok()?, &options)
                            .ok()?
                    }
                };
                let natural = Size::new(tree.size().width(), tree.size().height());
                let fitted = ContentFit::Contain.fit(natural, size);
                let (width, height) = texture_size(fitted);
                let mut pixmap = tiny_skia::Pixmap::new(width, height)?;
                resvg::render(
                    &tree,
                    tiny_skia::Transform::from_scale(
                        width as f32 / natural.width,
                        height as f32 / natural.height,
                    ),
                    &mut pixmap.as_mut(),
                );
                (raster_handle(pixmap, self.color), fitted)
            }
            Icon::Png(handle) => {
                let image::Handle::Rgba {
                    width,
                    height,
                    pixels,
                    ..
                } = handle
                else {
                    return None;
                };
                let fitted =
                    ContentFit::Contain.fit(Size::new(*width as f32, *height as f32), size);
                let (target_width, target_height) = texture_size(fitted);
                let target = (target_width.min(*width), target_height.min(*height));
                let handle = if target == (*width, *height) {
                    handle.clone()
                } else {
                    let rgba = resize_rgba(pixels, (*width, *height), target);
                    rgba_handle(target.0, target.1, rgba)
                };
                (handle, fitted)
            }
        };
        Some((handle, fitted))
    }
}

struct Raster {
    source: Icon,
    size: Size,
    color: Option<[u8; 3]>,
    image: Option<(image::Handle, Size)>,
}

type RasterCache = RefCell<Option<Raster>>;

impl<Message> Widget<Message, Theme, Renderer> for Graphic {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<RasterCache>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(RasterCache::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(
            Length::Fixed(self.size.width),
            Length::Fixed(self.size.height),
        )
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.resolve(
            Length::Fixed(self.size.width),
            Length::Fixed(self.size.height),
            self.size,
        ))
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        use iced_controls::render::image::Renderer as _;

        let bounds = layout.bounds();
        if !bounds.intersects(viewport) {
            return;
        }
        let size = bounds.size();
        let mut cache = tree.state.downcast_ref::<RasterCache>().borrow_mut();
        if cache.as_ref().is_none_or(|raster| {
            raster.size != size
                || raster.color != self.color
                || !raster.source.matches(&self.source)
        }) {
            *cache = Some(Raster {
                source: self.source.clone(),
                size,
                color: self.color,
                image: self.rasterize(size),
            });
        }
        if let Some((handle, size)) = cache.as_ref().and_then(|raster| raster.image.as_ref()) {
            let position = Point::new(
                bounds.center_x() - size.width / 2.0,
                bounds.center_y() - size.height / 2.0,
            );
            renderer.draw_image(
                image::Image::new(handle.clone())
                    .filter_method(image::FilterMethod::Linear)
                    .opacity(self.opacity),
                Rectangle::new(position, *size),
                bounds,
            );
        }
    }
}

impl<'a, Message: 'a> From<Graphic> for Element<'a, Message> {
    fn from(graphic: Graphic) -> Self {
        Element::new(graphic)
    }
}

pub(super) fn raster_handle(pixmap: tiny_skia::Pixmap, color: Option<[u8; 3]>) -> image::Handle {
    // 栅格化与合成使用预乘颜色，交给渲染器前恢复直通 RGBA。
    let (width, height) = (pixmap.width(), pixmap.height());
    let mut rgba = pixmap.take();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        if let Some(color) = color {
            pixel[..3].copy_from_slice(&color);
        } else if pixel[3] != 0 && pixel[3] != 255 {
            #[expect(clippy::expect_used, reason = "Pixmap 的数据为预乘 RGBA")]
            let color =
                tiny_skia::PremultipliedColorU8::from_rgba(pixel[0], pixel[1], pixel[2], pixel[3])
                    .expect("栅格缓冲区必须是预乘颜色")
                    .demultiply();
            *pixel = [color.red(), color.green(), color.blue(), color.alpha()];
        }
    }
    rgba_handle(width, height, rgba)
}

/// 缩小时按输出像素覆盖的面积取样，颜色按透明度加权，保留细线和半透明边缘。
fn resize_rgba(pixels: &[u8], (width, height): (u32, u32), (out_w, out_h): (u32, u32)) -> Vec<u8> {
    let scale_x = f64::from(width) / f64::from(out_w);
    let scale_y = f64::from(height) / f64::from(out_h);
    let area = scale_x * scale_y;
    let mut rgba = Vec::with_capacity(out_w as usize * out_h as usize * 4);
    for y in 0..out_h {
        let top = f64::from(y) * scale_y;
        let bottom = top + scale_y;
        for x in 0..out_w {
            let left = f64::from(x) * scale_x;
            let right = left + scale_x;
            let mut alpha = 0.0;
            let mut rgb = [0.0; 3];
            for sy in top as u32..(bottom.ceil() as u32).min(height) {
                let dy = bottom.min(f64::from(sy + 1)) - top.max(f64::from(sy));
                for sx in left as u32..(right.ceil() as u32).min(width) {
                    let dx = right.min(f64::from(sx + 1)) - left.max(f64::from(sx));
                    let offset = (sy as usize * width as usize + sx as usize) * 4;
                    let weight = f64::from(pixels[offset + 3]) * dx * dy;
                    alpha += weight;
                    for (channel, sum) in rgb.iter_mut().enumerate() {
                        *sum += f64::from(pixels[offset + channel]) * weight;
                    }
                }
            }
            if alpha == 0.0 {
                rgba.extend([0; 4]);
            } else {
                rgba.extend(rgb.map(|sum| (sum / alpha).round() as u8));
                rgba.push((alpha / area).round() as u8);
            }
        }
    }
    rgba
}

#[cfg(test)]
#[path = "../../../../tests/src/ui/controls/svg_geometry/graphic_test.rs"]
mod tests;

impl iced_controls::style::Icon for Icon {
    fn view<'a, Message: 'a>(self, size: u32, opacity: f32) -> Element<'a, Message> {
        self.view(size, opacity)
    }
}

pub(in crate::ui) fn dropdown_arrow(width: f32, color: Color) -> Element<'static, ()> {
    let handle = embedded_svg(crate::assets::navigation::TRIANGLE_DOWN);
    Graphic::new(handle, Size::new(width, width / 2.0))
        .color(color)
        .into()
}
