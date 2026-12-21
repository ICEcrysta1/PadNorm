//! 控件图标的 SVG 句柄、指定色替换、可见边界测量与栅格化。

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;

use iced::ContentFit;
use resvg::tiny_skia;
use resvg::usvg;

use super::Graphic;
use super::RasterCache;
use super::Tint;
use super::raster_handle;
use super::texture_size;
use crate::layout::Size;
use crate::render::image;
use crate::render::svg_renderer as svg;
use crate::style::Color;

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

impl Graphic {
    pub(super) fn render_svg(
        &self,
        handle: &svg::Handle,
        size: Size,
        color: Option<[u8; 3]>,
    ) -> Option<(image::Handle, Size)> {
        let options = usvg::Options::default();
        let tree = match handle.data() {
            svg::Data::Bytes(bytes) => usvg::Tree::from_data(bytes, &options).ok()?,
            svg::Data::Path(path) => {
                usvg::Tree::from_data(&fs_kit::read_bytes(path).ok()?, &options).ok()?
            }
        };
        let bounds = if self.fit_svg_content {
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
            let color = if let (Tint::WhiteForeground, Some([r, g, b])) = (&self.tint, color) {
                for pixel in pixmap.pixels_mut() {
                    let a = pixel.alpha();
                    if a != 0 && [pixel.red(), pixel.green(), pixel.blue()] == [a; 3] {
                        *pixel = tiny_skia::ColorU8::from_rgba(r, g, b, a).premultiply();
                    }
                }
                None
            } else {
                color
            };
            Some((raster_handle(pixmap, color), fitted))
        };
        if tree.filters().is_empty() || matches!(handle.data(), svg::Data::Path(_)) {
            return render();
        }
        // 切页会销毁控件树。只保留最近一张带滤镜的内存 SVG，避免重算滤镜阻塞过渡。
        thread_local! {
            static FILTERED: RasterCache = const { RefCell::new(None) };
        }
        FILTERED.with(|cache| self.cached_raster(cache, size, color, render))
    }
}
