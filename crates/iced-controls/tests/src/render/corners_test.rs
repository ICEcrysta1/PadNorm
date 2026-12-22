use iced::Border;
use iced::Size;
use iced::advanced::graphics::geometry::path::lyon_path::PathEvent;
use iced::advanced::renderer::Headless;

use super::*;
use crate::render::Renderer;

#[test]
fn asymmetric_corners_join_edges_and_diagonals_with_continuous_curvature() {
    let bounds = Rectangle::with_size(Size::new(64.0, 32.0));
    let radius = fit_radius(bounds, Radius::default().top_right(12).bottom_right(50));
    assert_eq!(radius.bottom_right, 16.0);
    let path = Path::new(|path| contour(path, bounds, radius.into()));
    let curves: Vec<_> = path
        .raw()
        .iter()
        .filter_map(|event| match event {
            PathEvent::Cubic {
                from,
                ctrl1,
                ctrl2,
                to,
            } => Some([from, ctrl1, ctrl2, to]),
            _ => None,
        })
        .collect();
    assert_eq!(curves.len(), 4);
    for &[first, second] in curves.as_chunks::<2>().0 {
        let [start, a, b, mid] = first;
        let [join, c, d, end] = second;
        assert_eq!(mid, join);
        assert_eq!((a - start).cross(b - a), 0.0);
        assert_eq!((end - d).cross(d - c), 0.0);
        // 两段端点速度相同，比较速度与加速度的叉积即可验证有符号曲率。
        let tangent = mid - b;
        assert!(tangent.length() > 0.0);
        assert!((tangent - (c - mid)).length() < 0.00001);
        assert!((tangent.cross(a - b) - tangent.cross(d - c)).abs() < 0.0001);
    }
}

#[test]
fn software_rounded_panel() {
    let mut renderer = iced::executor::Default::new()
        .unwrap()
        .block_on(Renderer::new(
            iced::Font::DEFAULT,
            14.0.into(),
            Some("tiny-skia"),
        ))
        .unwrap();
    check_panel(&mut renderer);
}

#[test]
#[ignore = "需要 GPU 的圆角描边与缓存回归"]
fn gpu_rounded_panel() {
    let mut renderer = crate::tests::headless_renderer();
    check_panel(&mut renderer);

    // 同一批次沿滚动方向移动，检查屏幕外裁剪、整数平移复用和超长代码块。
    let viewport = Rectangle::with_size(Size::new(64.0, 32.0));
    for (y, height) in [(-8.0, 16.0), (4.0, 16.0), (12.0, 16.0), (-32.0, 65536.0)] {
        renderer.reset(viewport);
        renderer.with_translation(Vector::new(0.0, y), |renderer| {
            renderer.fill_quad(
                Quad {
                    bounds: Rectangle::with_size(Size::new(64.0, height)),
                    border: Border::default().rounded(4),
                    ..Quad::default()
                },
                Color::WHITE,
            );
        });
        let pixels = renderer.screenshot(Size::new(80, 40), 1.25, Color::BLACK);
        for row in 0..40 {
            let inside = (y..y + height).contains(&((row as f32 + 0.5) / 1.25));
            assert_eq!(pixels[(row * 80 + 40) * 4], if inside { 255 } else { 0 });
        }
    }
}

fn check_panel(renderer: &mut Renderer) {
    let bounds = Rectangle::with_size(Size::new(64.0, 32.0));
    for (scale, fill) in [
        (1.0, Color::WHITE),
        (1.25, Color::WHITE),
        (1.5, Color::TRANSPARENT),
        (2.0, Color::WHITE),
    ] {
        renderer.reset(bounds);
        renderer.fill_quad(
            Quad {
                bounds,
                border: Border::default().width(4).rounded(12).color(Color::WHITE),
                ..Quad::default()
            },
            fill,
        );
        renderer.fill_quad(
            Quad {
                bounds: bounds.shrink(14),
                ..Quad::default()
            },
            Color::BLACK,
        );
        let size = Size::new((64.0 * scale) as u32, (32.0 * scale) as u32);
        let pixels = renderer.screenshot(size, scale, Color::BLACK);
        let physical = |v: u32| (v as f32 * scale) as usize;
        let red = |x, y| pixels[(physical(y) * size.width as usize + physical(x)) * 4];
        assert_eq!(red(0, 0), 0);
        assert_eq!(red(32, 1), 255);
        assert_eq!(red(32, 16), 0);
        assert_eq!(red(32, 10), if fill == Color::WHITE { 255 } else { 0 });
        if fill == Color::WHITE {
            for i in 5..12 {
                assert_eq!(red(i, i), 255, "不透明描边内缘不应露出底色");
            }
        }
    }
}
