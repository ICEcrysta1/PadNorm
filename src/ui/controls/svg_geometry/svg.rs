//! 从 SVG 提取可见范围与命中轮廓，显示纹理按所需清晰度生成并复用。

use crate::i18n::message;
use std::{
    fmt::Write,
    io,
    sync::{Arc, Mutex, OnceLock},
};

use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, renderer, widget::Tree};
use iced::widget::Shader;
use iced::{Color, Element, Event, Length, Point, Rectangle, Renderer, Size, Theme, mouse};
use resvg::{tiny_skia, usvg};
use serde::Deserialize;

use crate::ui::theme;

use super::super::graphic::{TEXTURE_SCALE, raster_handle};
use super::{
    flow::FlowProgram,
    glow::{FlowMap, GlowMask, INNER_BLUR_RADII, outer_blur_field, render_inner_glow, silhouette},
};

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
    glow: Mutex<Option<RenderedGlow>>,
    image: Mutex<Option<RenderedImage>>,
    flow: OnceLock<Arc<FlowMap>>,
}

struct RenderedGlow {
    width: f32,
    foreground: [u8; 3],
    pixmap: tiny_skia::Pixmap,
    flow: Arc<FlowMap>,
    mask: Arc<GlowMask>,
}

struct RenderedImage {
    width: f32,
    foreground: [u8; 3],
    selected: Option<Arc<SvgShape>>,
    highlight: Option<HighlightColors>,
    handle: iced::advanced::image::Handle,
}

#[derive(Clone, Copy, PartialEq)]
struct HighlightColors {
    outline: [u8; 3],
    background: Color,
    glow: Color,
}

impl HighlightColors {
    fn current() -> Self {
        let [r, g, b, _] = theme::blue().into_rgba8();
        Self {
            outline: [r, g, b],
            background: theme::background(),
            glow: theme::controller_inner_glow(),
        }
    }
}

/// 同一份 SVG 路径同时决定选中轮廓与鼠标命中区域。
pub(in crate::ui) struct SvgShape {
    handle: Mutex<Option<(f32, [u8; 3], iced::widget::svg::Handle)>>,
    paths: Vec<tiny_skia::Path>,
    bounds: Rectangle,
    mask: tiny_skia::Mask,
    fill_mask: tiny_skia::Mask,
    half: Option<HorizontalHalf>,
    sector: Option<[Point; 3]>,
}

impl SvgGeometry {
    pub fn view<'a, Message: 'a>(
        &self,
        size: Size,
        selected: Option<&Arc<SvgShape>>,
    ) -> Element<'a, Message> {
        let handle = self.image(size.width, selected);
        let size = Size::new(
            size.width + 2.0 * IMAGE_PADDING,
            size.height + 2.0 * IMAGE_PADDING,
        );
        Shader::new({
            let glow = self.glow.lock().unwrap();
            let glow = glow.as_ref().unwrap();
            FlowProgram(glow.flow.clone(), glow.mask.clone(), handle)
        })
        .width(size.width)
        .height(size.height)
        .into()
    }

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
            glow: Mutex::new(None),
            image: Mutex::new(None),
            flow: OnceLock::new(),
        })
    }

    /// 路径随显示尺寸缩放，描边保持素材原始逻辑像素宽度。
    pub fn image(
        &self,
        width: f32,
        selected: Option<&Arc<SvgShape>>,
    ) -> iced::advanced::image::Handle {
        let mut cached = self.image.lock().unwrap();
        let [r, g, b, _] = theme::controller_foreground().into_rgba8();
        let foreground = [r, g, b];
        let highlight = selected.map(|_| HighlightColors::current());
        if cached.as_ref().is_none_or(|previous| {
            previous.width != width
                || previous.foreground != foreground
                || previous.highlight != highlight
                || previous.selected.as_ref().map(Arc::as_ptr) != selected.map(Arc::as_ptr)
        }) {
            // 双倍尺寸栅格化保留抗锯齿，留白容纳手柄外侧的光晕。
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
            let mut glow = self.glow.lock().unwrap();
            if glow
                .as_ref()
                .is_none_or(|previous| previous.width != width || previous.foreground != foreground)
            {
                let mut linework =
                    tiny_skia::Pixmap::new(pixels, height).expect("手柄显示纹理尺寸必须有效");
                render_fixed_strokes(self.tree.root(), transform, &mut linework, foreground);
                // 剪影只读取线稿的透明度，前景换色时继续复用。
                let mask = glow
                    .as_ref()
                    .filter(|previous| previous.width == width)
                    .map_or_else(
                        || Arc::new(silhouette(&linework)),
                        |previous| previous.mask.clone(),
                    );
                let flow = self
                    .flow
                    .get_or_init(|| {
                        let scale = FLOW_MAP_WIDTH / self.bounds.width;
                        let mut reference = tiny_skia::Pixmap::new(
                            ((FLOW_MAP_WIDTH + 2.0 * IMAGE_PADDING) * 2.0).ceil() as u32,
                            ((self.bounds.height * scale + 2.0 * IMAGE_PADDING) * 2.0).ceil()
                                as u32,
                        )
                        .unwrap();
                        render_fixed_strokes(
                            self.tree.root(),
                            tiny_skia::Transform::from_row(
                                scale * 2.0,
                                0.0,
                                0.0,
                                scale * 2.0,
                                (IMAGE_PADDING - self.bounds.x * scale) * 2.0,
                                (IMAGE_PADDING - self.bounds.y * scale) * 2.0,
                            ),
                            &mut reference,
                            [255; 3],
                        );
                        let reference_mask = silhouette(&reference);
                        let field = outer_blur_field(&reference_mask);
                        Arc::new(FlowMap::new(
                            &field,
                            (reference_mask.width, reference_mask.height),
                        ))
                    })
                    .clone();
                *glow = Some(RenderedGlow {
                    width,
                    foreground,
                    pixmap: linework,
                    flow,
                    mask,
                });
            }
            let mut pixmap = glow.as_ref().unwrap().pixmap.clone();
            drop(glow);
            if let (Some(shape), Some(colors)) = (selected, highlight) {
                shape.draw_inner_glow(scale, transform, &mut pixmap, colors);
                let handle = shape.handle(scale, colors.outline);
                let iced::advanced::svg::Data::Bytes(bytes) = handle.data() else {
                    unreachable!("高亮始终来自内存")
                };
                let tree = usvg::Tree::from_data(bytes, &usvg::Options::default())
                    .expect("高亮路径必须有效");
                let bounds = shape.display_bounds(scale);
                // 与底图共用纹理和亚像素坐标，避免独立 SVG 控件再次取整、缩放。
                resvg::render(
                    &tree,
                    tiny_skia::Transform::from_row(
                        scale * TEXTURE_SCALE,
                        0.0,
                        0.0,
                        scale * TEXTURE_SCALE,
                        (IMAGE_PADDING + (bounds.x - self.bounds.x) * scale) * TEXTURE_SCALE,
                        (IMAGE_PADDING + (bounds.y - self.bounds.y) * scale) * TEXTURE_SCALE,
                    ),
                    &mut pixmap.as_mut(),
                );
            }
            *cached = Some(RenderedImage {
                width,
                foreground,
                selected: selected.cloned(),
                highlight,
                handle: raster_handle(pixmap, None),
            });
        }
        cached.as_ref().unwrap().handle.clone()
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
            handle: Mutex::new(None),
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

impl SvgShape {
    /// 只在生成选中纹理时绘制；局部缓冲区按全图像素对齐，避免高亮边缘发生位移。
    fn draw_inner_glow(
        &self,
        scale: f32,
        transform: tiny_skia::Transform,
        target: &mut tiny_skia::Pixmap,
        colors: HighlightColors,
    ) {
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
            .min(target.width() as f32) as u32;
        let bottom = ((bounds.y + bounds.height) * transform.sy + transform.ty + padding)
            .ceil()
            .min(target.height() as f32) as u32;
        let mut local = transform;
        local.tx -= x as f32;
        local.ty -= y as f32;
        let mut mask = tiny_skia::Mask::new(right - x, bottom - y).unwrap();
        for path in &self.paths {
            mask.fill_path(path, tiny_skia::FillRule::EvenOdd, true, local);
        }
        let mut glow = render_inner_glow(&mask, colors.background, colors.glow);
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
        target.draw_pixmap(
            x as i32,
            y as i32,
            glow.as_ref(),
            &tiny_skia::PixmapPaint::default(),
            tiny_skia::Transform::identity(),
            None,
        );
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

    /// 选中时才生成高亮；局部视口避免为小按键分配整张手柄大小的纹理。
    pub(in crate::ui) fn handle(&self, scale: f32, outline: [u8; 3]) -> iced::widget::svg::Handle {
        let mut cached = self.handle.lock().unwrap();
        if cached
            .as_ref()
            .is_none_or(|(previous, previous_outline, _)| {
                *previous != scale || *previous_outline != outline
            })
        {
            let bounds = self.display_bounds(scale);
            let [red, green, blue] = outline;
            let color = format!("#{red:02x}{green:02x}{blue:02x}");
            let mut svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}" viewBox="{} {} {} {}">"#,
                bounds.width, bounds.height, bounds.x, bounds.y, bounds.width, bounds.height
            );
            if self.half.is_some() {
                // 合成到整张底图时也必须保留半区裁剪，不能依赖 SVG 输出视口。
                write!(svg, r#"<defs><clipPath id="half"><rect x="{}" y="{}" width="{}" height="{}"/></clipPath></defs><g clip-path="url(#half)">"#, bounds.x, bounds.y, bounds.width, bounds.height).unwrap();
            }
            if let Some([a, b, c]) = self.sector {
                let extend =
                    1.0 + 2.0 * OUTLINE_PADDING / scale / self.bounds.width.min(self.bounds.height);
                let b = a + (b - a) * extend;
                let c = a + (c - a) * extend;
                write!(svg, r#"<defs><clipPath id="sector"><path d="M{} {}L{} {}L{} {}Z"/></clipPath></defs><g clip-path="url(#sector)">"#, a.x, a.y, b.x, b.y, c.x, c.y).unwrap();
            }
            for path in &self.paths {
                write!(
                    svg,
                    r#"<path fill="none" stroke="{color}" stroke-width="{}" d=""#,
                    OUTLINE_WIDTH / scale
                )
                .unwrap();
                for segment in path.segments() {
                    use tiny_skia::PathSegment::*;
                    match segment {
                        MoveTo(p) => write!(svg, "M{} {}", p.x, p.y),
                        LineTo(p) => write!(svg, "L{} {}", p.x, p.y),
                        QuadTo(a, b) => write!(svg, "Q{} {} {} {}", a.x, a.y, b.x, b.y),
                        CubicTo(a, b, c) => {
                            write!(svg, "C{} {} {} {} {} {}", a.x, a.y, b.x, b.y, c.x, c.y)
                        }
                        Close => write!(svg, "Z"),
                    }
                    .unwrap();
                }
                svg.push_str("\"/>");
            }
            if self.sector.is_some() {
                svg.push_str("</g>");
            }
            if self.half.is_some() {
                svg.push_str("</g>");
            }
            svg.push_str("</svg>");
            *cached = Some((
                scale,
                outline,
                iced::widget::svg::Handle::from_memory(svg.into_bytes()),
            ));
        }
        cached.as_ref().unwrap().2.clone()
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
        message: Message,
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
    message: Message,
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
        {
            shell.publish(self.message.clone());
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
        if self.contains(layout, cursor, viewport) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::None
        }
    }
}

#[cfg(test)]
#[path = "../../../../tests/src/ui/controls/svg_geometry/svg_test.rs"]
mod tests;
