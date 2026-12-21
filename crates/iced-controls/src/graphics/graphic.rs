//! SVG 与 PNG 共用的图像布局、像素缓存和绘制，按显示尺寸复用纹理。

mod svg;

use std::cell::Cell;
use std::cell::RefCell;
use std::io;
use std::rc::Rc;

use iced::ContentFit;
use iced::Radians;
use resvg::tiny_skia;
pub use svg::embedded_svg;
pub use svg::recolored_svg;

use crate::Element;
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
use crate::render::svg_renderer::Handle as SvgHandle;
use crate::render::widget::Tree;
use crate::render::widget::tree;
use crate::style::Color;
use crate::style::Style;
use crate::style::Theme;

/// 保留亚像素边缘，并限制最终纹理采样的缩小倍率。
pub(super) const TEXTURE_SCALE: f32 = 2.0;

fn texture_size(size: Size) -> (u32, u32) {
    (
        (size.width * TEXTURE_SCALE).ceil() as u32,
        (size.height * TEXTURE_SCALE).ceil() as u32,
    )
}

/// 以单色显示内嵌 SVG。传入 None 时跟随父控件当前的文字颜色与透明度。
pub fn operation_icon(data: &'static [u8], size: u32, color: impl Into<Option<Color>>) -> Graphic {
    let mut graphic = Graphic::square(embedded_svg(data), size);
    if let Some(color) = color.into() {
        graphic.tint = Tint::Fixed(color);
        graphic.opacity(color.a)
    } else {
        graphic.tint = Tint::Text;
        graphic.inherit_opacity()
    }
}

/// 由调用方所属缓存管理像素寿命，保留其渲染路径要求的像素格式。
#[expect(
    clippy::disallowed_methods,
    reason = "生成解码图片及渲染纹理句柄的统一入口"
)]
pub(super) fn rgba_handle(width: u32, height: u32, pixels: Vec<u8>) -> image::Handle {
    image::Handle::from_rgba(width, height, pixels)
}

/// 解码 PNG，生成渲染器使用的直通 RGBA 句柄。
pub fn decode_png(bytes: &[u8]) -> io::Result<image::Handle> {
    let pixmap = tiny_skia::Pixmap::decode_png(bytes).map_err(io::Error::other)?;
    Ok(raster_handle(pixmap, None))
}

#[derive(Clone)]
pub enum Icon {
    Svg(SvgHandle),
    Png(image::Handle),
}

impl From<SvgHandle> for Icon {
    fn from(handle: SvgHandle) -> Self {
        Self::Svg(handle)
    }
}

impl Icon {
    pub fn view<'a, Message: 'a>(self, size: u32, opacity: f32) -> Element<'a, Message> {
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

enum Tint {
    Original,
    Fixed(Color),
    Text,
    WhiteForeground,
}

/// 分组收起时朝右，下拉框默认朝下，仅在菜单向上展开时翻转。
#[derive(Clone, Copy)]
pub enum Arrow {
    Section,
    Dropdown,
}

impl Arrow {
    pub fn view(self, palette: impl Into<Style>, progress: &Rc<Cell<f32>>) -> Option<Graphic> {
        let palette = palette.into();
        let dim = palette.dimensions;
        let (svg, size) = match self {
            Self::Section => (palette.section_arrow?, dim.section_arrow_size),
            Self::Dropdown => (palette.dropdown_arrow?, dim.select_arrow_size),
        };
        let mut icon = operation_icon(
            svg,
            size,
            matches!(self, Self::Dropdown).then_some(palette.foreground_secondary),
        );
        icon.arrow_progress = Some((self, Rc::clone(progress)));
        Some(icon)
    }
}

pub struct Graphic {
    source: Icon,
    size: Size,
    tint: Tint,
    fit_svg_content: bool,
    arrow_progress: Option<(Arrow, Rc<Cell<f32>>)>,
    opacity: Option<f32>,
}

impl Graphic {
    pub fn square(source: impl Into<Icon>, size: u32) -> Self {
        Self {
            source: source.into(),
            size: Size::new(size as f32, size as f32),
            tint: Tint::Original,
            fit_svg_content: false,
            arrow_progress: None,
            opacity: Some(1.0),
        }
    }

    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = Some(opacity);
        self
    }

    /// 复用分组箭头的旋转方向，从朝右经过朝下转到朝左。
    pub fn horizontal_arrow(mut self, progress: f32) -> Self {
        self.arrow_progress = Some((Arrow::Section, Rc::new(Cell::new(2.0 * progress))));
        self
    }

    /// 按键图标按含描边的可见范围等比缩放，忽略 SVG 画布留白。
    pub(crate) fn fit_svg_content(mut self) -> Self {
        self.fit_svg_content = true;
        self
    }

    /// 下拉项的 SVG 仅替换白色前景，保留手柄彩色标记和插件 PNG 的原色。
    pub(crate) fn inherit_foreground(mut self) -> Self {
        if matches!(self.source, Icon::Svg(_)) {
            self.tint = Tint::WhiteForeground;
        }
        self.inherit_opacity()
    }

    fn inherit_opacity(mut self) -> Self {
        self.opacity = None;
        self
    }

    fn rasterize(
        &self,
        cache: &RasterCache,
        size: Size,
        text: Color,
    ) -> Option<(image::Handle, Size)> {
        let tint = match self.tint {
            Tint::Original => None,
            Tint::Fixed(color) => Some(color),
            Tint::Text | Tint::WhiteForeground => Some(text),
        };
        let color = tint.map(|color| {
            let [r, g, b, _] = color.into_rgba8();
            [r, g, b]
        });
        self.cached_raster(cache, size, color, || self.render(size, color))
    }

    fn render(&self, size: Size, color: Option<[u8; 3]>) -> Option<(image::Handle, Size)> {
        if size.width <= 0.0 || size.height <= 0.0 {
            return None;
        }
        match &self.source {
            Icon::Svg(handle) => self.render_svg(handle, size, color),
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
                Some((handle, fitted))
            }
        }
    }

    fn cached_raster(
        &self,
        cache: &RasterCache,
        size: Size,
        color: Option<[u8; 3]>,
        render: impl FnOnce() -> Option<(image::Handle, Size)>,
    ) -> Option<(image::Handle, Size)> {
        let mut cache = cache.borrow_mut();
        if cache.as_ref().is_none_or(|raster| {
            raster.size != size
                || raster.color != color
                || raster.fit_svg_content != self.fit_svg_content
                || !raster.source.matches(&self.source)
        }) {
            *cache = Some(Raster {
                source: self.source.clone(),
                size,
                color,
                fit_svg_content: self.fit_svg_content,
                image: render(),
            });
        }
        cache.as_ref()?.image.clone()
    }
}

struct Raster {
    source: Icon,
    size: Size,
    color: Option<[u8; 3]>,
    fit_svg_content: bool,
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
        style: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        use crate::render::image::Renderer as _;

        let mut bounds = layout.bounds();
        // 只对齐旋转框的起点，避免奇数宽高的小箭头在半像素处丢掉一行。
        let rotation = if let Some((arrow, progress)) = &self.arrow_progress {
            bounds.x = bounds.x.round();
            bounds.y = bounds.y.round();
            Radians(match arrow {
                Arrow::Section => (progress.get() - 1.0) * std::f32::consts::FRAC_PI_2,
                Arrow::Dropdown => progress.get().min(0.0) * std::f32::consts::PI,
            })
        } else {
            Radians(0.0)
        };
        if !bounds.intersects(viewport) {
            return;
        }
        let size = bounds.size();
        let cache = tree.state.downcast_ref::<RasterCache>();
        if let Some((handle, size)) = self.rasterize(cache, size, style.text_color) {
            let position = Point::new(
                bounds.center_x() - size.width / 2.0,
                bounds.center_y() - size.height / 2.0,
            );
            renderer.draw_image(
                image::Image::new(handle)
                    .rotation(rotation)
                    .filter_method(image::FilterMethod::Linear)
                    .opacity(self.opacity.unwrap_or(style.text_color.a)),
                Rectangle::new(position, size),
                if rotation.0 == 0.0 {
                    bounds
                } else {
                    bounds.rotate(rotation)
                },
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
#[path = "../../tests/src/graphics/graphic_test.rs"]
mod tests;
