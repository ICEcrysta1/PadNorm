//! 从 SVG 提取可见范围与命中轮廓，显示纹理按所需清晰度生成并复用。

use crate::i18n::message;
use std::collections::VecDeque;
use std::io;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;

use iced::Color;
use iced::Element;
use iced::Event;
use iced::Length;
use iced::Point;
use iced::Rectangle;
use iced::Renderer;
use iced::Size;
use iced::Theme;
use iced::advanced::Clipboard;
use iced::advanced::Layout;
use iced::advanced::Shell;
use iced::advanced::Widget;
use iced::advanced::layout;
use iced::advanced::renderer;
use iced::advanced::widget::Tree;
use iced::mouse;
use iced::widget::Shader;
use resvg::tiny_skia;
use resvg::usvg;
use serde::Deserialize;

use crate::ui::theme::Palette;

use super::super::graphic::TEXTURE_SCALE;
use super::super::graphic::rgba_handle;
use super::flow::FlowProgram;
use super::flow::HighlightPatch;
use super::flow::RESIDENT_SIZES;
use super::flow::promote;
use super::glow::FlowMap;
use super::glow::GlowMask;
use super::glow::INNER_BLUR_RADII;
use super::glow::outer_blur_field;
use super::glow::render_inner_glow;
use super::glow::resample_mask;
use super::glow::silhouette;

/// 手柄四周容纳外发光的留白，单位为界面逻辑像素。
pub(in crate::ui) const IMAGE_PADDING: f32 = 42.0;
/// 选中轮廓的局部视口留白，单位为界面逻辑像素，需覆盖描边和抗锯齿边缘。
const OUTLINE_PADDING: f32 = 3.0;
/// 手柄底图与选中轮廓的描边宽度，单位为界面逻辑像素。
const OUTLINE_WIDTH: f32 = 2.0;
/// 相位只依赖手柄形状，使用固定参考尺寸生成一次；实时模糊按当前显示尺寸在GPU计算。
const FLOW_MAP_WIDTH: f32 = 320.0;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::ui) enum HorizontalHalf {
    Left,
    Right,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::ui) enum DpadSector {
    Up,
    Right,
    Down,
    Left,
}

pub(in crate::ui) struct SvgGeometry {
    pub bounds: Rectangle,
    tree: usvg::Tree,
    textures: Mutex<Textures>,
    flow: OnceLock<Arc<FlowMap>>,
}

#[derive(Default)]
struct Textures {
    base: VecDeque<BaseTexture>,
    highlights: VecDeque<SelectedTexture>,
}

struct BaseTexture {
    width: f32,
    foreground: [u8; 3],
    image: iced::advanced::image::Handle,
    mask: Arc<GlowMask>,
}

struct SelectedTexture {
    base: iced::advanced::image::Id,
    shape: Arc<SvgShape>,
    colors: HighlightColors,
    patch: HighlightPatch,
}

#[derive(Clone, Copy, PartialEq)]
struct HighlightColors {
    outline: [u8; 3],
    background: Color,
    glow: Color,
}

impl HighlightColors {
    fn current(palette: Palette) -> Self {
        let [r, g, b, _] = palette.blue.into_rgba8();
        Self {
            outline: [r, g, b],
            background: palette.background,
            glow: palette.controller_inner_glow,
        }
    }
}

/// 同一份 SVG 路径同时决定选中轮廓与鼠标命中区域。
pub(in crate::ui) struct SvgShape {
    paths: Vec<tiny_skia::Path>,
    bounds: Rectangle,
    mask: tiny_skia::Mask,
    fill_mask: tiny_skia::Mask,
    half: Option<HorizontalHalf>,
    sector: Option<[Point; 3]>,
}

#[derive(Clone)]
pub(in crate::ui) struct ControllerImage(FlowProgram, f32);

impl ControllerImage {
    #[cfg(test)]
    pub(in crate::ui) fn handle(&self) -> iced::advanced::image::Handle {
        self.0.2.clone()
    }

    #[cfg(test)]
    pub(in crate::ui) fn highlight(&self) -> Option<([u32; 2], &iced::advanced::image::Handle)> {
        self.0.5.as_ref().map(|patch| (patch.origin, &patch.image))
    }

    pub(in crate::ui) fn padding(&self, width: f32) -> f32 {
        IMAGE_PADDING * width / self.1
    }

    pub(in crate::ui) fn view<'a, Message: 'a>(&self, size: Size) -> Element<'a, Message> {
        let padding = 2.0 * self.padding(size.width);
        Shader::new(self.0.clone())
            .width(size.width + padding)
            .height(size.height + padding)
            .into()
    }
}

impl SvgGeometry {
    /// 只在加载素材时执行；页面缓存结果，缩放时只变换坐标。
    pub fn from_svg(bytes: &[u8]) -> io::Result<Self> {
        let tree =
            usvg::Tree::from_data(bytes, &usvg::Options::default()).map_err(io::Error::other)?;
        let size = Size::new(tree.size().width(), tree.size().height());
        // 用有界精度栅格测量实际可见范围；显示纹理在页面需要时生成。
        let scale = (2048.0 / size.width.max(size.height)).min(2.0);
        let width = (size.width * scale).ceil() as u32 + 8;
        let height = (size.height * scale).ceil() as u32 + 8;
        let mut pixmap = tiny_skia::Pixmap::new(width, height)
            .ok_or_else(|| io::Error::other(message::err_ui_svg_buffer()))?;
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
            return Err(io::Error::other(message::err_ui_svg_empty()));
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
            textures: Mutex::new(Textures::default()),
            flow: OnceLock::new(),
        })
    }

    fn raster(&self, width: f32) -> (u32, u32, tiny_skia::Transform) {
        let scale = width / self.bounds.width;
        let pixels = ((width + 2.0 * IMAGE_PADDING) * TEXTURE_SCALE).ceil() as u32;
        let height =
            ((self.bounds.height * scale + 2.0 * IMAGE_PADDING) * TEXTURE_SCALE).ceil() as u32;
        let transform = tiny_skia::Transform::from_row(
            scale * TEXTURE_SCALE,
            0.0,
            0.0,
            scale * TEXTURE_SCALE,
            (IMAGE_PADDING - self.bounds.x * scale) * TEXTURE_SCALE,
            (IMAGE_PADDING - self.bounds.y * scale) * TEXTURE_SCALE,
        );
        (pixels, height, transform)
    }

    fn linework(&self, width: f32, foreground: [u8; 3]) -> tiny_skia::Pixmap {
        let (pixels, height, transform) = self.raster(width);
        let mut pixmap = tiny_skia::Pixmap::new(pixels, height).expect("手柄显示纹理尺寸必须有效");
        render_fixed_strokes(self.tree.root(), transform, &mut pixmap, foreground);
        pixmap
    }

    /// 调用方在后台准备纹理。外光晕跟随当前线稿的剪影，首份剪影同时生成流光相位。
    pub fn prepare(
        &self,
        palette: Palette,
        width: f32,
        selected: Option<&Arc<SvgShape>>,
    ) -> ControllerImage {
        let mut textures = self.textures.lock().unwrap();
        let [r, g, b, _] = palette.controller_foreground.into_rgba8();
        let foreground = [r, g, b];
        if !promote(&mut textures.base, |base| {
            base.width == width && base.foreground == foreground
        }) {
            let linework = self.linework(width, foreground);
            // 线稿颜色不影响剪影，同尺寸换色可以复用模糊和流光数据。
            let mask = textures
                .base
                .iter()
                .find(|base| base.width == width)
                .map_or_else(|| Arc::new(silhouette(&linework)), |base| base.mask.clone());
            textures.base.push_front(BaseTexture {
                width,
                foreground,
                mask,
                image: rgba_handle(linework.width(), linework.height(), linework.take()),
            });
            textures.base.truncate(RESIDENT_SIZES);
        }
        let base = textures.base.front().unwrap();
        let mask = base.mask.clone();
        let image = base.image.clone();
        let patch = selected.map(|shape| {
            let colors = HighlightColors::current(palette);
            if !promote(&mut textures.highlights, |entry| {
                entry.base == image.id()
                    && Arc::ptr_eq(&entry.shape, shape)
                    && entry.colors == colors
            }) {
                let (width_pixels, height_pixels, transform) = self.raster(width);
                let (origin, glow) = shape.raster_highlight(
                    width / self.bounds.width,
                    transform,
                    [width_pixels, height_pixels],
                    colors,
                );
                textures.highlights.push_front(SelectedTexture {
                    base: image.id(),
                    shape: shape.clone(),
                    colors,
                    patch: highlight_patch(&image, origin, glow),
                });
                textures.highlights.truncate(2 * RESIDENT_SIZES);
            }
            textures.highlights.front().unwrap().patch.clone()
        });
        drop(textures);
        let flow = self.flow.get_or_init(|| {
            let reference = (width != FLOW_MAP_WIDTH).then(|| {
                let (width_pixels, height_pixels, _) = self.raster(FLOW_MAP_WIDTH);
                resample_mask(
                    &mask,
                    [width_pixels, height_pixels],
                    width / FLOW_MAP_WIDTH,
                    IMAGE_PADDING * TEXTURE_SCALE,
                )
            });
            let mask = reference.as_ref().unwrap_or(&mask);
            let field = outer_blur_field(mask);
            Arc::new(FlowMap::new(&field, (mask.width, mask.height)))
        });
        ControllerImage(
            FlowProgram(
                flow.clone(),
                mask,
                image,
                palette.controller_flow,
                [palette.background, palette.controller_glow],
                patch,
            ),
            width,
        )
    }

    pub fn shape(
        &self,
        ids: &[String],
        half: Option<HorizontalHalf>,
        sector: Option<DpadSector>,
    ) -> io::Result<Option<Arc<SvgShape>>> {
        if ids.is_empty() {
            return Ok(None);
        }
        let mut paths = Vec::new();
        for id in ids {
            let node = self
                .tree
                .node_by_id(id)
                .ok_or_else(|| io::Error::other(message::err_ui_svg_outline(&id)))?;
            collect_paths(node, &mut paths)?;
        }
        let first = paths
            .first()
            .ok_or_else(|| io::Error::other(message::err_ui_outline_path()))?
            .bounds();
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
        let middle = bounds.center_x();
        bounds = Rectangle::new(
            Point::new(bounds.x.floor() - 3.0, bounds.y.floor() - 3.0),
            Size::new(bounds.width.ceil() + 6.0, bounds.height.ceil() + 6.0),
        );
        let sector = sector.map(|direction| {
            let middle = bounds.center();
            let top_left = bounds.position();
            let top_right = Point::new(bounds.x + bounds.width, bounds.y);
            let bottom_left = Point::new(bounds.x, bounds.y + bounds.height);
            let bottom_right = Point::new(bounds.x + bounds.width, bounds.y + bounds.height);
            match direction {
                DpadSector::Up => [middle, top_left, top_right],
                DpadSector::Right => [middle, top_right, bottom_right],
                DpadSector::Down => [middle, bottom_right, bottom_left],
                DpadSector::Left => [middle, bottom_left, top_left],
            }
        });
        // 从实际矢量轮廓中线分区；局部视口与命中蒙版使用同一裁剪范围。
        match half {
            Some(HorizontalHalf::Left) => bounds.width = middle - bounds.x,
            Some(HorizontalHalf::Right) => {
                bounds.width -= middle - bounds.x;
                bounds.x = middle;
            }
            None => {}
        }
        let mut mask = tiny_skia::Mask::new(
            (bounds.width * 2.0).ceil() as u32,
            (bounds.height * 2.0).ceil() as u32,
        )
        .ok_or_else(|| io::Error::other(message::err_ui_hit_region()))?;
        let transform =
            tiny_skia::Transform::from_row(2.0, 0.0, 0.0, 2.0, -bounds.x * 2.0, -bounds.y * 2.0);
        for path in &paths {
            mask.fill_path(path, tiny_skia::FillRule::EvenOdd, true, transform);
        }
        // 保留未扩张的形状供引线贴合描边；点击区域继续向外扩张。
        let mut fill_mask = mask.clone();
        for path in &paths {
            if let Some(outline) = path.stroke(
                &tiny_skia::Stroke {
                    width: 3.0,
                    ..Default::default()
                },
                2.0,
            ) {
                mask.fill_path(&outline, tiny_skia::FillRule::Winding, true, transform);
            }
        }
        if let Some([a, b, c]) = sector {
            let mut clip = tiny_skia::PathBuilder::new();
            clip.move_to(a.x, a.y);
            clip.line_to(b.x, b.y);
            clip.line_to(c.x, c.y);
            clip.close();
            // 圆盘十字键按对角线分为四区，高亮与点击采用同一裁剪轮廓。
            let clip = clip.finish().unwrap();
            for mask in [&mut mask, &mut fill_mask] {
                mask.intersect_path(&clip, tiny_skia::FillRule::Winding, true, transform);
            }
        }
        Ok(Some(Arc::new(SvgShape {
            paths,
            bounds,
            mask,
            fill_mask,
            half,
            sector,
        })))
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
                let transformed = path
                    .data()
                    .clone()
                    .transform(path.abs_transform())
                    .unwrap()
                    .transform(transform)
                    .unwrap();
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
                    stroke.width = stroke.width.min(OUTLINE_WIDTH) * 2.0;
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

fn collect_paths(node: &usvg::Node, paths: &mut Vec<tiny_skia::Path>) -> io::Result<()> {
    match node {
        usvg::Node::Path(path) => paths.push(
            path.data()
                .clone()
                .transform(path.abs_transform())
                .ok_or_else(|| io::Error::other(message::err_ui_outline_transform()))?,
        ),
        usvg::Node::Group(group) => {
            for child in group.children() {
                collect_paths(child, paths)?;
            }
        }
        _ => return Err(io::Error::other(message::err_ui_outline_vector())),
    }
    Ok(())
}

/// 只拷贝高亮覆盖区域，保留原来先做预乘合成再插值的像素关系。
fn highlight_patch(
    base: &iced::advanced::image::Handle,
    origin: [u32; 2],
    overlay: tiny_skia::Pixmap,
) -> HighlightPatch {
    let iced::advanced::image::Handle::Rgba { width, pixels, .. } = base else {
        unreachable!("手柄底图必须是已解码RGBA");
    };
    let size = tiny_skia::IntSize::from_wh(overlay.width(), overlay.height()).unwrap();
    let row_bytes = size.width() as usize * 4;
    let mut local = Vec::with_capacity(row_bytes * size.height() as usize);
    for row in origin[1]..origin[1] + size.height() {
        let start = ((row * *width + origin[0]) * 4) as usize;
        local.extend_from_slice(&pixels[start..start + row_bytes]);
    }
    let mut local = tiny_skia::Pixmap::from_vec(local, size).unwrap();
    local.draw_pixmap(
        0,
        0,
        overlay.as_ref(),
        &tiny_skia::PixmapPaint::default(),
        tiny_skia::Transform::identity(),
        None,
    );
    HighlightPatch {
        origin,
        image: rgba_handle(size.width(), size.height(), local.take()),
    }
}

impl SvgShape {
    /// 局部高亮沿用底图的像素网格。
    fn raster_highlight(
        &self,
        scale: f32,
        transform: tiny_skia::Transform,
        [width, height]: [u32; 2],
        colors: HighlightColors,
    ) -> ([u32; 2], tiny_skia::Pixmap) {
        let bounds = self.display_bounds(scale);
        // 跨过裁剪中线保留完整卷积邻域，不能先裁掉相邻轮廓再模糊。
        let padding = (INNER_BLUR_RADII.into_iter().sum::<usize>() + 1) as f32;
        let x = (bounds.x * transform.sx + transform.tx - padding)
            .floor()
            .max(0.0) as u32;
        let y = (bounds.y * transform.sy + transform.ty - padding)
            .floor()
            .max(0.0) as u32;
        let right = ((bounds.x + bounds.width) * transform.sx + transform.tx + padding)
            .ceil()
            .min(width as f32) as u32;
        let bottom = ((bounds.y + bounds.height) * transform.sy + transform.ty + padding)
            .ceil()
            .min(height as f32) as u32;
        let mut local = transform;
        local.tx -= x as f32;
        local.ty -= y as f32;
        let mut mask = tiny_skia::Mask::new(right - x, bottom - y).unwrap();
        for path in &self.paths {
            mask.fill_path(path, tiny_skia::FillRule::EvenOdd, true, local);
        }
        let mut glow = render_inner_glow(&mask, colors.background, colors.glow);
        let mut paint = tiny_skia::Paint::default();
        let [r, g, b] = colors.outline;
        paint.set_color_rgba8(r, g, b, 255);
        let stroke = tiny_skia::Stroke {
            width: OUTLINE_WIDTH / scale,
            ..Default::default()
        };
        for path in &self.paths {
            glow.stroke_path(path, &paint, &stroke, local, None);
        }
        if self.half.is_some() || self.sector.is_some() {
            let mut clip = tiny_skia::Mask::new(mask.width(), mask.height()).unwrap();
            let rect = tiny_skia::Rect::from_xywh(bounds.x, bounds.y, bounds.width, bounds.height)
                .unwrap();
            clip.fill_path(
                &tiny_skia::PathBuilder::from_rect(rect),
                tiny_skia::FillRule::Winding,
                true,
                local,
            );
            if let Some([a, b, c]) = self.sector {
                let mut sector = tiny_skia::PathBuilder::new();
                sector.move_to(a.x, a.y);
                sector.line_to(b.x, b.y);
                sector.line_to(c.x, c.y);
                sector.close();
                clip.intersect_path(
                    &sector.finish().unwrap(),
                    tiny_skia::FillRule::Winding,
                    true,
                    local,
                );
            }
            glow.apply_mask(&clip);
        }
        ([x, y], glow)
    }

    pub fn bounds(&self) -> Rectangle {
        self.bounds
    }

    pub fn display_bounds(&self, scale: f32) -> Rectangle {
        let padding = OUTLINE_PADDING / scale;
        let mut bounds = self.bounds.expand(padding);
        // 半区的中线裁剪保持不动，只在外侧扩展描边留白。
        match self.half {
            Some(HorizontalHalf::Left) => bounds.width -= padding,
            Some(HorizontalHalf::Right) => {
                bounds.x += padding;
                bounds.width -= padding;
            }
            None => {}
        }
        bounds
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

#[cfg(test)]
#[path = "../../../../tests/src/ui/controls/svg_geometry/svg_test.rs"]
mod tests;
