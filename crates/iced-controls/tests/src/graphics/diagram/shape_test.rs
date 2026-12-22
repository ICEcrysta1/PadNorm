use super::*;

impl SvgShape {
    pub(in crate::graphics::diagram) fn draw_highlight(
        &self,
        scale: f32,
        transform: tiny_skia::Transform,
        target: &mut tiny_skia::Pixmap,
        colors: HighlightColors,
    ) {
        let ([x, y], glow) = self
            .raster_highlight(
                scale,
                transform,
                target.as_ref(),
                colors,
                tiny_skia::BlendMode::SourceOver,
            )
            .unwrap();
        target.draw_pixmap(
            x as i32,
            y as i32,
            glow.as_ref(),
            &tiny_skia::PixmapPaint::default(),
            tiny_skia::Transform::identity(),
            None,
        );
    }
}

fn highlight_pixmap(shape: &SvgShape, scale: f32) -> (tiny_skia::Pixmap, Rectangle) {
    let palette = SvgStyle::test();
    let bounds = shape.display_bounds(scale);
    let mut pixmap = tiny_skia::Pixmap::new(
        (bounds.width * scale * 2.0).ceil() as u32,
        (bounds.height * scale * 2.0).ceil() as u32,
    )
    .unwrap();
    let colors = HighlightColors::current(palette);
    shape.draw_highlight(
        scale,
        tiny_skia::Transform::from_row(
            scale * 2.0,
            0.0,
            0.0,
            scale * 2.0,
            -bounds.x * scale * 2.0,
            -bounds.y * scale * 2.0,
        ),
        &mut pixmap,
        colors,
    );
    (pixmap, bounds)
}

#[test]
fn selected_inner_glow_fades_inside_the_shape_without_spilling() {
    let source = br#"<svg xmlns="http://www.w3.org/2000/svg" width="220" height="220"><path id="button" d="M10 10H210V210H10Z M40 40H60V60H40Z" fill-rule="evenodd"/></svg>"#;
    let geometry = SvgGeometry::from_svg(source).unwrap();
    let shape = geometry.shape(&["button".into()], None).unwrap().unwrap();
    for scale in [0.5, 1.0, 2.0] {
        let (pixmap, bounds) = highlight_pixmap(&shape, scale);
        let alpha = |x: f32, y: f32| {
            pixmap
                .pixel(
                    ((x - bounds.x) * scale * 2.0) as u32,
                    ((y - bounds.y) * scale * 2.0) as u32,
                )
                .unwrap()
                .alpha()
        };
        let near = alpha(10.0 + 3.0 / scale, 150.0);
        let far = alpha(10.0 + 9.0 / scale, 150.0);
        assert!(
            near > far && far > 0,
            "内光晕应由边缘向内部衰减: {near}, {far}"
        );
        assert!(alpha(120.0, 120.0) <= 2, "远离轮廓的内部不应有均匀填充");
        assert_eq!(alpha(5.0, 150.0), 0, "光晕不能溢出轮廓");
        assert_eq!(alpha(50.0, 50.0), 0, "孔洞内不能出现光晕");
    }
}

#[test]
fn shape_hit_testing_respects_transforms_cutouts_and_holes() {
    let source = br#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="200"><g transform="translate(20 30)"><path id="button" fill-rule="evenodd" d="M0 0H100V100H70V40H30V100H0Z M10 10H20V20H10Z"/></g></svg>"#;
    let geometry = SvgGeometry::from_svg(source).unwrap();
    let shape = geometry.shape(&["button".into()], None).unwrap().unwrap();
    assert!(shape.contains(Point::new(25.0, 35.0)));
    assert!(geometry.bounds.contains(Point::new(70.0, 110.0)));
    assert!(
        !shape.contains(Point::new(70.0, 110.0)),
        "不能用包围盒覆盖按钮缺口"
    );
    assert!(
        !shape.contains(Point::new(35.0, 45.0)),
        "孔洞不属于按钮内部"
    );
    assert!(
        !shape.contains(Point::new(5.0, 5.0)),
        "命中必须应用 SVG 变换"
    );
    let (pixmap, _) = highlight_pixmap(&shape, 1.0);
    assert!(pixmap.pixel(22, 22).unwrap().alpha() > 0);
    assert_eq!(pixmap.pixel(42, 42).unwrap().alpha(), 0);
    assert!(geometry.shape(&["missing".into()], None).is_err());
    assert!(geometry.shape(&[], None).unwrap().is_none());
}

#[test]
fn horizontal_halves_clip_highlights_and_hits_at_the_transformed_shape_middle() {
    let source = br#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="200"><g transform="translate(20.25 30)"><path id="pad" fill-rule="evenodd" d="M0 0H100V100H70V40H30V100H0Z M10 10H20V20H10Z"/></g></svg>"#;
    let geometry = SvgGeometry::from_svg(source).unwrap();
    let left = geometry
        .shape(&["pad".into()], Some(SvgRegion::Half(HorizontalHalf::Left)))
        .unwrap()
        .unwrap();
    let right = geometry
        .shape(
            &["pad".into()],
            Some(SvgRegion::Half(HorizontalHalf::Right)),
        )
        .unwrap()
        .unwrap();
    assert_eq!(left.bounds().x + left.bounds().width, 70.25);
    assert_eq!(right.bounds().x, 70.25);
    for scale in [0.25, 1.0, 3.0] {
        let bounds = left.display_bounds(scale);
        assert_eq!(bounds.x + bounds.width, 70.25);
        assert_eq!(right.display_bounds(scale).x, 70.25);
    }
    assert!(!left.contains(Point::new(70.25, 35.0)));
    assert!(right.contains(Point::new(70.25, 35.0)));
    for (shape, inside, opposite) in [
        (&left, Point::new(25.0, 35.0), Point::new(115.0, 35.0)),
        (&right, Point::new(115.0, 35.0), Point::new(25.0, 35.0)),
    ] {
        assert!(shape.contains(inside));
        assert!(!shape.contains(opposite));
        assert!(
            !shape.contains(Point::new(70.0, 110.0)),
            "裁剪仍保留原轮廓缺口"
        );
        let (pixmap, bounds) = highlight_pixmap(shape, 1.0);
        let x = ((inside.x - bounds.x) * 2.0) as u32;
        let y = ((inside.y - bounds.y) * 2.0) as u32;
        assert!(pixmap.pixel(x, y).unwrap().alpha() > 0);
    }
    assert!(!left.contains(Point::new(35.0, 45.0)), "半区命中仍排除孔洞");
}
