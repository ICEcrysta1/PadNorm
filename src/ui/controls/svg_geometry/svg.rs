//! 从 SVG 提取可见范围与命中轮廓，显示纹理按所需清晰度生成并复用。

use std::collections::VecDeque;
use std::io;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;

use iced_controls::Element;
use iced_controls::interaction::Clipboard;
use iced_controls::interaction::Event;
use iced_controls::interaction::Shell;
use iced_controls::interaction::mouse;
use iced_controls::layout::Length;
use iced_controls::layout::Point;
use iced_controls::layout::Rectangle;
use iced_controls::layout::Size;
use iced_controls::render::Layout;
use iced_controls::render::Renderer;
use iced_controls::render::Widget;
use iced_controls::render::layout;
use iced_controls::render::renderer;
use iced_controls::render::shader;
use iced_controls::render::widget::Tree;
use iced_controls::style::Color;
use iced_controls::style::Theme;
use resvg::tiny_skia;
use resvg::usvg;
use serde::Deserialize;

use super::flow::FlowProgram;
use super::flow::HighlightPatch;
use super::flow::RESIDENT_SIZES;
use super::flow::promote;
use super::glow::FlowMap;
use super::glow::GlowMask;
use super::glow::INNER_BLUR_RADII;
use super::glow::outer_blur_field;
use super::glow::render_inner_glow;
use super::glow::silhouette;
use super::graphic::TEXTURE_SCALE;
use super::graphic::rgba_handle;
use crate::i18n::message;
use crate::ui::theme::Palette;

/// 手柄四周容纳外发光的留白，单位为界面逻辑像素。
pub(in crate::ui) const IMAGE_PADDING: f32 = 42.0;
/// 选中轮廓的局部视口留白，单位为界面逻辑像素，需覆盖描边和抗锯齿边缘。
const OUTLINE_PADDING: f32 = 3.0;
/// 手柄底图与选中轮廓的描边宽度，单位为界面逻辑像素。
const OUTLINE_WIDTH: f32 = 2.0;
/// 剪影、外发光宽度和相位共用同一手柄参考尺寸。
const FLOW_MAP_WIDTH: f32 = 320.0;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::ui) enum HorizontalHalf {
    Left,
    Right,
}

pub(in crate::ui) struct SvgGeometry {
    pub bounds: Rectangle,
    tree: usvg::Tree,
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
    image: iced_controls::render::image::Handle,
}

struct SelectedTexture {
    base: iced_controls::render::image::Id,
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
}

#[derive(Clone)]
pub(in crate::ui) struct ControllerImage(FlowProgram);

impl ControllerImage {
    #[cfg(test)]
    pub(in crate::ui) fn handle(&self) -> iced_controls::render::image::Handle {
        self.0.2.clone()
    }

    #[cfg(test)]
    pub(in crate::ui) fn highlight(
        &self,
    ) -> Option<([u32; 2], &iced_controls::render::image::Handle)> {
        self.0.5.as_ref().map(|patch| (patch.origin, &patch.image))
    }

    #[cfg(test)]
    pub(in crate::ui) fn flow_elapsed(tree: &iced_controls::render::widget::Tree) -> Option<f32> {
        use iced_controls::render::widget::tree::State;

        if let State::Some(state) = &tree.state
            && let Some(flow) = state.downcast_ref::<super::flow::FlowAnimation>()
        {
            return Some(flow.elapsed);
        }
        tree.children.iter().find_map(Self::flow_elapsed)
    }

    pub(in crate::ui) fn padding(width: f32) -> f32 {
        IMAGE_PADDING * width / FLOW_MAP_WIDTH
    }

    pub(in crate::ui) fn outline_half_width(width: f32, raster_width: f32) -> f32 {
        OUTLINE_WIDTH * 0.5 * width / raster_width
    }

    pub(in crate::ui) fn view<'a, Message: 'a>(&self, size: Size) -> Element<'a, Message> {
        let padding = 2.0 * Self::padding(size.width);
        let full = Size::new(size.width + padding, size.height + padding);
        let mut program = self.0.clone();
        program.6 = Some(full.width);
        shader(program).width(full.width).height(full.height).into()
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
        #[expect(clippy::expect_used, reason = "手柄可视宽度有上限，栅格保留正的边距")]
        let mut pixmap = tiny_skia::Pixmap::new(pixels, height).expect("手柄显示纹理尺寸必须有效");
        render_fixed_strokes(self.tree.root(), transform, &mut pixmap, foreground);
        pixmap
    }

    /// 调用方在后台准备线稿和高亮，并为每个型号复用同一份流光参考剪影。
    pub fn prepare(
        &self,
        palette: Palette,
        width: f32,
        selected: Option<&Arc<SvgShape>>,
    ) -> ControllerImage {
        #[expect(
            clippy::expect_used,
            reason = "持锁渲染失败后不复用部分初始化的纹理缓存"
        )]
        let mut textures = self.textures.lock().expect("手柄纹理缓存锁未中毒");
        let [r, g, b, _] = palette.controller_foreground.into_rgba8();
        let foreground = [r, g, b];
        if !promote(&mut textures.base, |base| {
            base.width == width && base.foreground == foreground
        }) {
            let linework = self.linework(width, foreground);
            textures.base.push_front(BaseTexture {
                width,
                foreground,
                image: rgba_handle(linework.width(), linework.height(), linework.take()),
            });
            textures.base.truncate(RESIDENT_SIZES);
        }
        #[expect(clippy::expect_used, reason = "基础纹理已插入或移动到缓存首位")]
        let base = textures.base.front().expect("基础纹理已生成或移到缓存首位");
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
            #[expect(clippy::expect_used, reason = "本次高亮已插入或移动到缓存首位")]
            let highlight = textures
                .highlights
                .front()
                .expect("选区高亮已生成或移到缓存首位");
            highlight.patch.clone()
        });
        drop(textures);
        let (map, mask) = self.flow.get_or_init(|| {
            let mask = silhouette(&self.linework(FLOW_MAP_WIDTH, [255; 3]));
            let field = outer_blur_field(&mask);
            let map = FlowMap::new(&field, (mask.width, mask.height));
            (Arc::new(map), Arc::new(mask))
        });
        ControllerImage(FlowProgram(
            map.clone(),
            mask.clone(),
            image,
            palette.controller_flow,
            [palette.background, palette.controller_glow],
            patch,
            None,
        ))
    }

    pub fn shape(
        &self,
        ids: &[String],
        half: Option<HorizontalHalf>,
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
        let fill_mask = mask.clone();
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
        Ok(Some(Arc::new(SvgShape {
            paths,
            bounds,
            mask,
            fill_mask,
            half,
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
                #[expect(
                    clippy::expect_used,
                    reason = "内置 SVG 及按显示尺寸计算的栅格变换保持有限坐标"
                )]
                let transformed = path
                    .data()
                    .clone()
                    .transform(path.abs_transform())
                    .expect("SVG 路径绝对变换后的坐标必须有限")
                    .transform(transform)
                    .expect("SVG 路径栅格变换后的坐标必须有限");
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
    base: &iced_controls::render::image::Handle,
    origin: [u32; 2],
    overlay: tiny_skia::Pixmap,
) -> HighlightPatch {
    let iced_controls::render::image::Handle::Rgba { width, pixels, .. } = base else {
        unreachable!("手柄底图必须是已解码RGBA");
    };
    #[expect(clippy::expect_used, reason = "高亮 Pixmap 的宽高来自有效尺寸")]
    let size = tiny_skia::IntSize::from_wh(overlay.width(), overlay.height())
        .expect("高亮图像的宽高已通过尺寸校验");
    let row_bytes = size.width() as usize * 4;
    let mut local = Vec::with_capacity(row_bytes * size.height() as usize);
    for row in origin[1]..origin[1] + size.height() {
        let start = ((row * *width + origin[0]) * 4) as usize;
        local.extend_from_slice(&pixels[start..start + row_bytes]);
    }
    #[expect(
        clippy::expect_used,
        reason = "底图按高亮尺寸逐行复制了完整的 RGBA 像素"
    )]
    let mut local =
        tiny_skia::Pixmap::from_vec(local, size).expect("逐行复制的底图像素必须匹配高亮区域尺寸");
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
        #[expect(clippy::expect_used, reason = "选区已按轮廓解析并映射到底图的像素网格")]
        let mut mask = tiny_skia::Mask::new(right - x, bottom - y)
            .expect("高亮区域必须在栅格中形成有效的遮罩尺寸");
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
        if self.half.is_some() {
            #[expect(clippy::expect_used, reason = "分区裁剪复用已构建遮罩的宽高")]
            let mut clip = tiny_skia::Mask::new(mask.width(), mask.height())
                .expect("分区裁剪遮罩复用已校验的高亮遮罩尺寸");
            #[expect(clippy::expect_used, reason = "触摸板已从原轮廓分割成具有正宽高的区域")]
            let rect = tiny_skia::Rect::from_xywh(bounds.x, bounds.y, bounds.width, bounds.height)
                .expect("触摸板分区边界必须形成有效的裁剪矩形");
            clip.fill_path(
                &tiny_skia::PathBuilder::from_rect(rect),
                tiny_skia::FillRule::Winding,
                true,
                local,
            );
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
