use super::*;

#[test]
fn png_reduction_preserves_thin_pixels_and_ignores_transparent_rgb() {
    let clear = [0, 0, 255, 0];
    let red = [255, 0, 0, 255];
    let mut source = [clear; 25];
    source[0] = red;
    source[12] = red;
    let icon = Icon::Png(image::Handle::from_rgba(5, 5, source.concat()));
    let graphic = Graphic::square(icon, 1);
    let (image::Handle::Rgba { pixels, .. }, size) = graphic.rasterize(graphic.size).unwrap()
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
    let (image::Handle::Rgba { pixels, .. }, size) = graphic.rasterize(graphic.size).unwrap()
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
}
