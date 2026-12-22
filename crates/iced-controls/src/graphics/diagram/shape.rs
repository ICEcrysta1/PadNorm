//! 选区的矢量路径、局部裁剪、命中蒙版和高亮绘制。

use std::sync::Arc;

use resvg::tiny_skia;
use resvg::usvg;
use serde::Deserialize;

use super::geometry::SvgError;
use super::geometry::SvgGeometry;
use super::glow::INNER_BLUR_RADII;
use super::glow::render_inner_glow;
use super::leader::Side;
use super::texture::MAX_TEXTURE_DIMENSION;
use super::texture::OUTLINE_WIDTH;
use super::texture::SvgStyle;
use crate::layout::Point;
use crate::layout::Rectangle;
use crate::layout::Size;
use crate::style::Color;

/// 命中蒙版四周的留白，单位为 SVG 坐标。
const HIT_PADDING: f32 = 3.0;
/// 选中轮廓的局部视口留白，单位为界面逻辑像素，需覆盖描边和抗锯齿边缘。
const OUTLINE_PADDING: f32 = 3.0;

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

#[derive(Clone, Copy, PartialEq)]
pub(super) struct HighlightColors {
    pub(super) fill: Color,
    pub(super) outline: Color,
    pub(super) background: Color,
    pub(super) glow: Color,
}

impl HighlightColors {
    pub(super) fn current(style: SvgStyle) -> Self {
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

impl SvgGeometry {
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
    pub(super) fn raster_highlight(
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
}

#[cfg(test)]
#[path = "../../../tests/src/graphics/diagram/shape_test.rs"]
mod tests;
