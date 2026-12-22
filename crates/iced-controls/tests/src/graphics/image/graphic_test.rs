#![expect(
    clippy::disallowed_methods,
    reason = "栅格测试直接提供已知 RGBA 输入，独立验证图像控件"
)]

use super::*;

#[test]
fn dropdown_arrow_turns_from_right_towards_the_menu() {
    let style = Style {
        dropdown_arrow: Some(b"<svg/>"),
        ..Style::default()
    };
    let progress = Rc::new(Cell::new(0.0));
    let arrow = Arrow::Dropdown.view(style, &progress).unwrap();
    // 原始 SVG 朝下。正负进度分别表示向下和向上弹出。
    for (value, degrees) in [
        (0.0, -90.0),
        (0.5, -45.0),
        (1.0, 0.0),
        (-0.5, -135.0),
        (-1.0, -180.0),
    ] {
        progress.set(value);
        assert!((arrow.arrow_rotation().unwrap().0.to_degrees() - degrees).abs() < 0.001);
    }
}

#[test]
fn embedded_svg_keeps_original_and_reuses_only_the_current_tint() {
    let source = "<svg fill='#FFFFFF' stroke='#EEF2F6'/>";
    let original = embedded_svg(source.as_bytes());
    let first = recolored_svg(source, &["#FFFFFF"], Color::BLACK);
    let reused = recolored_svg(source, &["#FFFFFF"], Color::BLACK);
    let changed = recolored_svg(source, &["#FFFFFF"], Color::WHITE);
    let different = recolored_svg(source, &["#EEF2F6"], Color::BLACK);

    assert_eq!(first.id(), reused.id());
    assert_eq!(
        first.id(),
        recolored_svg(source, &["#FFFFFF"], Color::BLACK).id()
    );
    assert_ne!(first.id(), changed.id());
    assert_ne!(first.id(), different.id());
    assert_ne!(first.id(), original.id());
    assert_eq!(embedded_svg(source.as_bytes()).id(), original.id());
}

#[test]
fn selector_foreground_follows_text_without_recoloring_gamepad_symbols() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="3" height="1"><rect width="1" height="1" fill="#fff"/><rect x="1" width="1" height="1" fill="#e73246"/><rect x="2" width="1" height="1" fill="#fff" fill-opacity="0.5"/></svg>"##;
    let icon = Graphic::select_icon(embedded_svg(source).into(), 3);
    let cache = RasterCache::default();
    for color in [
        Color::from_rgb8(167, 170, 186),
        Color::from_rgb8(238, 238, 245),
    ] {
        let (image::Handle::Rgba { pixels, .. }, _) =
            icon.rasterize(&cache, icon.size, color).unwrap()
        else {
            panic!("下拉图标应输出 RGBA 纹理");
        };
        assert_eq!(pixels[..4], color.into_rgba8());
        assert_eq!(pixels[12..16], [231, 50, 70, 255]);
        assert_eq!(pixels[16..19], color.into_rgba8()[..3]);
        assert!((127..=128).contains(&pixels[19]));
    }
}

#[test]
fn filtered_svg_reuses_pixels_across_widgets_until_color_or_size_changes() {
    let source = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8">
        <filter id="blur"><feGaussianBlur stdDeviation="1"/></filter>
        <rect width="8" height="8" fill="#FFFFFF" filter="url(#blur)"/>
    </svg>"##;
    let raster = |color, size| {
        let graphic = Graphic::square(recolored_svg(source, &["#FFFFFF"], color), size);
        graphic
            .rasterize(&RasterCache::default(), graphic.size, Color::BLACK)
            .unwrap()
            .0
            .id()
    };
    let original = raster(Color::BLACK, 8);
    assert_eq!(original, raster(Color::BLACK, 8));
    let recolored = raster(Color::WHITE, 8);
    assert_ne!(original, recolored);
    assert_ne!(recolored, raster(Color::WHITE, 16));
}

#[test]
fn png_reduction_preserves_thin_pixels_and_ignores_transparent_rgb() {
    let clear = [0, 0, 255, 0];
    let red = [255, 0, 0, 255];
    let mut source = [clear; 25];
    source[0] = red;
    source[12] = red;
    let icon = Icon::Png(image::Handle::from_rgba(5, 5, source.concat()));
    let graphic = Graphic::square(icon, 1);
    let (image::Handle::Rgba { pixels, .. }, size) = graphic
        .rasterize(&RasterCache::default(), graphic.size, Color::BLACK)
        .unwrap()
    else {
        panic!("图像控件必须输出 RGBA 纹理");
    };
    assert_eq!(size, Size::new(1.0, 1.0));
    assert_eq!(
        pixels.as_ref(),
        [255, 0, 0, 51, 255, 0, 0, 10, 255, 0, 0, 10, 255, 0, 0, 10]
    );
}

#[test]
fn svg_uses_the_same_fitted_raster_path_with_antialiased_edges() {
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 10"><path d="M0 0h20v10z"/></svg>"#;
    let graphic = operation_icon(svg, 10, Color::WHITE);
    let cache = RasterCache::default();
    let (image::Handle::Rgba { pixels, .. }, size) = graphic
        .rasterize(&cache, graphic.size, Color::BLACK)
        .unwrap()
    else {
        panic!("图像控件必须输出 RGBA 纹理");
    };
    assert_eq!(size, Size::new(10.0, 5.0));
    assert_eq!(pixels.len(), 20 * 10 * 4);
    assert!(
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[..3] == [255; 3] && (1..255).contains(&pixel[3]))
    );
    // 同一按钮切换状态时，缓存必须跟随实际前景色刷新。
    let inherited = operation_icon(svg, 10, None);
    for color in [Color::BLACK, Color::WHITE] {
        let (image::Handle::Rgba { pixels, .. }, _) =
            inherited.rasterize(&cache, inherited.size, color).unwrap()
        else {
            panic!("图像控件必须输出 RGBA 纹理");
        };
        assert!(pixels.as_chunks::<4>().0.contains(&color.into_rgba8()));
    }
}
