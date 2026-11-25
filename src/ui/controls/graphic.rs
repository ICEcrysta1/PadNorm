//! SVG 与 PNG 共用的图像控件，按显示尺寸缓存栅格结果。

use std::{cell::RefCell, collections::HashMap, sync::Arc};

use iced::advanced::{
    Layout, Widget, image, layout, renderer, svg,
    widget::{Tree, tree},
};
use iced::{Color, ContentFit, Element, Length, Point, Rectangle, Renderer, Size, Theme, mouse};
use resvg::{tiny_skia, usvg};

use crate::plugins::PngIcon;

/// 保留亚像素边缘，并限制最终纹理采样的缩小倍率。
pub(super) const TEXTURE_SCALE: f32 = 2.0;

pub(in crate::ui) fn operation_icon(data: &'static [u8], size: u32, color: Color) -> Graphic {
    thread_local! {
        static HANDLES: RefCell<HashMap<(*const u8, usize), svg::Handle>> = RefCell::default();
    }
    // 内置素材在进程内地址固定，按地址和长度查找时无需再次哈希 SVG 内容。
    let handle = HANDLES.with(|handles| {
        handles
            .borrow_mut()
            .entry((data.as_ptr(), data.len()))
            .or_insert_with(|| svg::Handle::from_memory(data))
            .clone()
    });
    Graphic::square(handle, size).color(color).opacity(color.a)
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
                handle: image::Handle::from_rgba(asset.width, asset.height, asset.rgba.clone()),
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
                        usvg::Tree::from_data(&std::fs::read(path).ok()?, &options).ok()?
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
                    image::Handle::from_rgba(target.0, target.1, rgba)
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
        use iced::advanced::image::Renderer as _;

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
            let color =
                tiny_skia::PremultipliedColorU8::from_rgba(pixel[0], pixel[1], pixel[2], pixel[3])
                    .expect("栅格缓冲区必须是预乘颜色")
                    .demultiply();
            *pixel = [color.red(), color.green(), color.blue(), color.alpha()];
        }
    }
    image::Handle::from_rgba(width, height, rgba)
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
#[path = "../../../tests/src/ui/controls/graphic_test.rs"]
mod tests;
