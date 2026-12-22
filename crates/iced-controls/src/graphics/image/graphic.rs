//! SVG 与 PNG 共用的图像布局、像素缓存和绘制，按显示尺寸复用纹理。

use std::borrow::Cow;
use std::cell::Cell;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use iced::ContentFit;
use iced::Radians;
use resvg::tiny_skia;
use resvg::usvg;

use super::raster::Tint;
use super::raster::raster_handle;
use super::raster::resize_rgba;
use super::raster::rgba_handle;
use super::raster::texture_size;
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
use crate::render::svg_renderer as svg;
use crate::render::widget::Tree;
use crate::render::widget::tree;
use crate::style::Color;
use crate::style::Style;
use crate::style::Theme;

pub fn embedded_svg(data: &'static [u8]) -> svg::Handle {
    cached_svg(data, &[], None, || Cow::Borrowed(data))
}

/// 替换调用方指定的 SVG 颜色字面量，保留其余颜色。
pub fn recolored_svg(
    source: &'static str,
    replaced: &'static [&'static str],
    foreground: Color,
) -> svg::Handle {
    let Some((first, remaining)) = replaced.split_first() else {
        return embedded_svg(source.as_bytes());
    };
    let [red, green, blue, _] = foreground.into_rgba8();
    cached_svg(
        source.as_bytes(),
        replaced,
        Some([red, green, blue]),
        || {
            let color = format!("#{red:02x}{green:02x}{blue:02x}");
            let mut source = source.replace(*first, &color);
            for from in remaining {
                source = source.replace(from, &color);
            }
            Cow::Owned(source.into_bytes())
        },
    )
}

#[expect(
    clippy::disallowed_methods,
    reason = "按素材身份和当前前景色复用 SVG 句柄的统一入口"
)]
fn cached_svg(
    data: &'static [u8],
    replaced: &'static [&'static str],
    foreground: Option<[u8; 3]>,
    render: impl FnOnce() -> Cow<'static, [u8]>,
) -> svg::Handle {
    type SvgHandles =
        HashMap<(*const u8, usize, &'static [&'static str], bool), (Option<[u8; 3]>, svg::Handle)>;
    thread_local! {
        static HANDLES: RefCell<SvgHandles> = RefCell::default();
    }
    // 下拉框的白色蒙版与手柄图的主题色版本同时使用，避免两处互相淘汰缓存。
    let key = (
        data.as_ptr(),
        data.len(),
        replaced,
        foreground == Some([255; 3]),
    );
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

/// 以单色显示内嵌 SVG。传入 None 时跟随父控件当前的文字颜色与透明度。
pub fn operation_icon(data: &'static [u8], size: u32, color: impl Into<Option<Color>>) -> Graphic {
    let color = color.into();
    Graphic {
        mode: Mode::Operation(color),
        opacity: color.map(|color| color.a),
        ..Graphic::square(embedded_svg(data), size)
    }
}

#[derive(Clone)]
pub enum Icon {
    Svg(svg::Handle),
    Png(image::Handle),
}

impl From<svg::Handle> for Icon {
    fn from(handle: svg::Handle) -> Self {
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

enum Mode {
    Original,
    Operation(Option<Color>),
    Selector,
}

/// 分组与下拉框收起时均朝右，展开时沿内容出现的方向旋转。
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
        icon.arrow_progress = Some(Rc::clone(progress));
        Some(icon)
    }
}

pub struct Graphic {
    source: Icon,
    size: Size,
    mode: Mode,
    arrow_progress: Option<Rc<Cell<f32>>>,
    opacity: Option<f32>,
}

impl Graphic {
    pub fn square(source: impl Into<Icon>, size: u32) -> Self {
        Self {
            source: source.into(),
            size: Size::new(size as f32, size as f32),
            mode: Mode::Original,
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
        self.arrow_progress = Some(Rc::new(Cell::new(2.0 * progress)));
        self
    }

    fn arrow_rotation(&self) -> Option<Radians> {
        let progress = self.arrow_progress.as_ref()?.get();
        Some(Radians((progress - 1.0) * std::f32::consts::FRAC_PI_2))
    }

    /// 下拉项的 SVG 按可见范围缩放，只替换白色前景。PNG 保留原色。
    pub(crate) fn select_icon(source: Icon, size: u32) -> Self {
        Self {
            mode: Mode::Selector,
            opacity: None,
            ..Self::square(source, size)
        }
    }

    fn rasterize(
        &self,
        cache: &RasterCache,
        size: Size,
        text: Color,
    ) -> Option<(image::Handle, Size)> {
        let rgb = |color: Color| {
            let [r, g, b, _] = color.into_rgba8();
            [r, g, b]
        };
        let tint = match self.mode {
            Mode::Operation(color) => Some(Tint::Solid(rgb(color.unwrap_or(text)))),
            Mode::Selector if matches!(self.source, Icon::Svg(_)) => {
                Some(Tint::WhiteForeground(rgb(text)))
            }
            Mode::Original | Mode::Selector => None,
        };
        self.cached_raster(cache, size, tint, || self.render(size, tint))
    }

    fn render(&self, size: Size, tint: Option<Tint>) -> Option<(image::Handle, Size)> {
        if size.width <= 0.0 || size.height <= 0.0 {
            return None;
        }
        match &self.source {
            Icon::Svg(handle) => self.render_svg(handle, size, tint),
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

    fn render_svg(
        &self,
        handle: &svg::Handle,
        size: Size,
        tint: Option<Tint>,
    ) -> Option<(image::Handle, Size)> {
        let options = usvg::Options::default();
        let tree = match handle.data() {
            svg::Data::Bytes(bytes) => usvg::Tree::from_data(bytes, &options).ok()?,
            svg::Data::Path(path) => {
                usvg::Tree::from_data(&fs_kit::read_bytes(path).ok()?, &options).ok()?
            }
        };
        let bounds = if matches!(self.mode, Mode::Selector) {
            tree.root().abs_stroke_bounding_box()
        } else {
            tree.size().to_rect(0.0, 0.0)?
        };
        let natural = Size::new(bounds.width(), bounds.height());
        let fitted = ContentFit::Contain.fit(natural, size);
        let (width, height) = texture_size(fitted);
        let render = || {
            let mut pixmap = tiny_skia::Pixmap::new(width, height)?;
            resvg::render(
                &tree,
                tiny_skia::Transform::from_scale(
                    width as f32 / natural.width,
                    height as f32 / natural.height,
                )
                .pre_translate(-bounds.x(), -bounds.y()),
                &mut pixmap.as_mut(),
            );
            Some((raster_handle(pixmap, tint), fitted))
        };
        if tree.filters().is_empty() || matches!(handle.data(), svg::Data::Path(_)) {
            return render();
        }
        // 切页会销毁控件树。只保留最近一张带滤镜的内存 SVG，避免重算滤镜阻塞过渡。
        thread_local! {
            static FILTERED: RasterCache = const { RefCell::new(None) };
        }
        FILTERED.with(|cache| self.cached_raster(cache, size, tint, render))
    }

    fn cached_raster(
        &self,
        cache: &RasterCache,
        size: Size,
        tint: Option<Tint>,
        render: impl FnOnce() -> Option<(image::Handle, Size)>,
    ) -> Option<(image::Handle, Size)> {
        let mut cache = cache.borrow_mut();
        if cache.as_ref().is_none_or(|raster| {
            raster.size != size || raster.tint != tint || !raster.source.matches(&self.source)
        }) {
            *cache = Some(Raster {
                source: self.source.clone(),
                size,
                tint,
                image: render(),
            });
        }
        cache.as_ref()?.image.clone()
    }
}

struct Raster {
    source: Icon,
    size: Size,
    tint: Option<Tint>,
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
        let rotation = if let Some(rotation) = self.arrow_rotation() {
            bounds.x = bounds.x.round();
            bounds.y = bounds.y.round();
            rotation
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

#[cfg(test)]
#[path = "../../../tests/src/graphics/image/graphic_test.rs"]
mod tests;
