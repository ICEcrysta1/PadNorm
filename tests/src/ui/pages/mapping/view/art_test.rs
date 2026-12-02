use iced_controls::Element;
use iced_controls::graphics::HorizontalHalf;
use iced_controls::graphics::SvgGeometry;
use iced_controls::graphics::SvgImage;
use iced_controls::interaction::mouse;
use iced_controls::layout::Point;
use iced_controls::layout::Rectangle;
use iced_controls::layout::Size;
use iced_controls::layout::Vector;
use iced_controls::render::CoreRenderer as _;
use iced_controls::render::Layout;
use iced_controls::render::Renderer;
use iced_controls::render::image;
use iced_controls::render::layout;
use iced_controls::render::renderer;
use iced_controls::render::renderer::Headless;
use iced_controls::render::widget::Tree;
use iced_controls::style::Color;
use iced_controls::style::Theme;

use super::GamepadArt;
use crate::mapping::gamepad::device::models::DEVICES;
use crate::ui::theme;
use crate::ui::theme::Palette;

const RASTER_PADDING: f32 = 42.0;
const RASTER_SCALE: f32 = 2.0;

fn sample(
    prepared: &SvgImage,
    geometry: &SvgGeometry,
    point: Point,
    size: f32,
) -> ([u8; 4], [u8; 4]) {
    let scale = size / geometry.bounds.width;
    let x = ((RASTER_PADDING + (point.x - geometry.bounds.x) * scale) * RASTER_SCALE) as u32;
    let y = ((RASTER_PADDING + (point.y - geometry.bounds.y) * scale) * RASTER_SCALE) as u32;
    let image::Handle::Rgba { width, pixels, .. } = prepared.handle() else {
        panic!("预期 RGBA 底图");
    };
    let original = pixels.as_chunks::<4>().0[(y * width + x) as usize];
    let Some((
        [left, top],
        image::Handle::Rgba {
            width,
            height,
            pixels,
            ..
        },
    )) = prepared.highlight()
    else {
        return (original, original);
    };
    if x >= left && x < left + width && y >= top && y < top + height {
        let selected = pixels.as_chunks::<4>().0[((y - top) * width + x - left) as usize];
        (original, selected)
    } else {
        (original, original)
    }
}

#[test]
#[ignore = "需要GPU的 Xbox 扳机与肩键间隙回归"]
fn xbox_trigger_gaps_keep_the_outer_glow() {
    let geometry =
        SvgGeometry::from_line_art(GamepadArt::for_model("xbox_360").unwrap().svg).unwrap();
    #[expect(clippy::disallowed_methods, reason = "测试以红色通道单独测量外发光")]
    let style = iced_controls::graphics::SvgStyle {
        foreground: Color::BLACK,
        outer_glow: Color::from_rgb8(255, 0, 0),
        ..Default::default()
    };
    let content_width = 320.0;
    let scale = content_width / geometry.bounds.width;
    let content = Size::new(content_width, geometry.bounds.height * scale);
    let prepared = geometry.prepare(style, content.width, None).unwrap();
    let padding = prepared.display_padding(content.width);
    let size = Size::new(
        content.width + 2.0 * padding,
        content.height + 2.0 * padding,
    );
    let width = (size.width * RASTER_SCALE).ceil() as u32;
    let height = (size.height * RASTER_SCALE).ceil() as u32;
    let bounds = Rectangle::with_size(size);
    let runtime = <iced_controls::runtime::executor::Default as iced_controls::runtime::executor::Executor>::new().unwrap();
    let mut renderer = runtime
        .block_on(<Renderer as Headless>::new(
            theme::FONT,
            theme::TEXT_SIZE.into(),
            Some("wgpu"),
        ))
        .unwrap();
    let mut view: Element<'_, ()> = prepared.view(content);
    let mut tree = Tree::new(&view);
    let node = view
        .as_widget_mut()
        .layout(&mut tree, &renderer, &layout::Limits::new(size, size));
    renderer.reset(bounds);
    view.as_widget().draw(
        &tree,
        &mut renderer,
        &Theme::Dark,
        &renderer::Style {
            text_color: Color::WHITE,
        },
        Layout::new(&node),
        mouse::Cursor::Unavailable,
        &bounds,
    );
    let pixels = Headless::screenshot(
        &mut renderer,
        Size::new(width, height),
        RASTER_SCALE,
        Color::BLACK,
    );
    for (x, y) in [(756.0, 133.3), (770.4, 135.5), (785.0, 138.9)] {
        for x in [x, 1200.0 - x] {
            let px = ((padding + (x - geometry.bounds.x) * scale) * RASTER_SCALE) as u32;
            let py = ((padding + (y - geometry.bounds.y) * scale) * RASTER_SCALE) as u32;
            let red = pixels[((py * width + px) * 4) as usize];
            assert!(red > 20, "Xbox 扳机与肩键间隙 ({x}, {y}) 失去外发光：{red}");
        }
    }
}

#[test]
fn dualsense_face_symbols_keep_two_pixel_strokes_at_different_sizes() {
    let palette = theme::controller_style(Palette::default());
    for device in DEVICES.iter().filter(|device| !device.is_xbox()) {
        let geometry =
            SvgGeometry::from_line_art(GamepadArt::for_model(device.id).unwrap().svg).unwrap();
        for width in [300.0, 600.0, 900.0] {
            let image = geometry.prepare(palette, width, None).unwrap().handle();
            let iced_controls::render::image::Handle::Rgba {
                width: pixels_width,
                pixels,
                ..
            } = image
            else {
                panic!("预期RGBA")
            };
            let scale = width / geometry.bounds.width;
            for (x, y, horizontal) in [
                (817.28, 246.774, false),
                (766.158, 279.684, false),
                (881.806, 290.538, true),
            ] {
                let x = ((RASTER_PADDING + (x - geometry.bounds.x) * scale) * 2.0) as i32;
                let y = ((RASTER_PADDING + (y - geometry.bounds.y) * scale) * 2.0) as i32;
                let coverage: f32 = (-4..=4)
                    .map(|offset| {
                        let (x, y) = if horizontal {
                            (x + offset, y)
                        } else {
                            (x, y + offset)
                        };
                        pixels[((y as u32 * pixels_width + x as u32) * 4 + 3) as usize] as f32
                            / 255.0
                            / 2.0
                    })
                    .sum();
                assert!(
                    (coverage - 2.0).abs() < 0.1,
                    "{} 显示宽度{width}时符号描边应为2px，实际{coverage}px",
                    device.id
                );
            }
        }
    }
}

#[test]
fn touchpad_regions_follow_their_curved_tops_without_changing_the_display() {
    let palette = theme::controller_style(Palette::default());
    for device in DEVICES.iter().filter(|device| !device.is_xbox()) {
        let (outside_y, top_inside_y) = if device.id == "dualsense_edge" {
            (170.0, 180.0)
        } else {
            (155.0, 164.0)
        };
        let art = GamepadArt::for_model(device.id).unwrap();
        let geometry = SvgGeometry::from_line_art(art.svg).unwrap();
        let original: String = std::str::from_utf8(art.svg)
            .unwrap()
            .lines()
            .filter(|line| !line.contains("id=\"touchpad_region\""))
            .map(|line| format!("{line}\n"))
            .collect();
        let original = SvgGeometry::from_line_art(original.as_bytes()).unwrap();
        assert_eq!(geometry.bounds, original.bounds);
        let image = geometry.prepare(palette, 600.0, None).unwrap().handle();
        let original_image = original.prepare(palette, 600.0, None).unwrap().handle();
        let (
            iced_controls::render::image::Handle::Rgba { pixels, .. },
            iced_controls::render::image::Handle::Rgba {
                pixels: original_pixels,
                ..
            },
        ) = (image, original_image)
        else {
            panic!("预期RGBA")
        };
        assert_eq!(pixels, original_pixels, "分区轮廓不能改变手柄底图");
        for (half, x, other_x) in [
            (HorizontalHalf::Left, 550.0, 650.0),
            (HorizontalHalf::Right, 650.0, 550.0),
        ] {
            let shape = geometry
                .shape(&["touchpad_region".into()], Some(half))
                .unwrap()
                .unwrap();
            assert!(shape.contains(Point::new(x, 200.0)));
            assert!(
                shape.contains(Point::new(x, top_inside_y)),
                "上缘曲线内不能漏掉填充"
            );
            assert!(
                !shape.contains(Point::new(x, outside_y)),
                "上缘外的横条不能属于触摸板"
            );
            assert!(
                !shape.contains(Point::new(other_x, 200.0)),
                "不能跨过左右分区中线"
            );
            for width in [317.25, 633.5] {
                let base = geometry.prepare(palette, width, None).unwrap().handle();
                let selected = geometry.prepare(palette, width, Some(&shape)).unwrap();
                assert_eq!(selected.handle().id(), base.id());
                let (before, after) =
                    sample(&selected, &geometry, Point::new(x, top_inside_y), width);
                assert!(after[3] > 0 && before != after, "选中半区上缘必须有高亮");
                for point in [Point::new(other_x, top_inside_y), Point::new(x, outside_y)] {
                    let (before, after) = sample(&selected, &geometry, point, width);
                    assert_eq!(before, after, "高亮不能跨越半区和上缘");
                }
            }
        }
    }
}

#[test]
fn shoulder_highlights_follow_the_controller_top_edge() {
    for (model, anchor, body) in [
        ("xbox_360", [420.0, 151.0], [410.0, 169.0]),
        ("dualsense_5", [381.141, 172.060], [382.25, 180.75]),
        ("dualsense_edge", [381.141, 172.060], [385.75, 180.25]),
    ] {
        let geometry =
            SvgGeometry::from_line_art(GamepadArt::for_model(model).unwrap().svg).unwrap();
        for (id, right) in [
            ("left_shoulder_region", false),
            ("right_shoulder_region", true),
        ] {
            let shape = geometry.shape(&[id.into()], None).unwrap().unwrap();
            let point = |[x, y]: [f32; 2]| Point::new(if right { 1200.0 - x } else { x }, y);
            let inside = point(anchor);
            let body = point(body);
            assert!(shape.contains_fill(inside), "{model} {id} 丢失肩键区域");
            // 这些机身采样点落在真实上沿与旧的直线闭合边之间。
            assert!(!shape.contains_fill(body), "{model} {id} 的填充侵入机身");

            let style = theme::controller_style(Palette::default());
            let width = geometry.bounds.width;
            let image = geometry.prepare(style, width, Some(&shape)).unwrap();
            let (before, after) = sample(&image, &geometry, inside, width);
            assert_ne!(before, after, "{model} {id} 缺少选中高亮");
            // 机身采样往里移开描边宽度，检查内发光有无越界。
            let (before, after) = sample(&image, &geometry, body + Vector::new(0.0, 3.0), width);
            assert_eq!(before, after, "{model} {id}");
        }
    }
}

#[test]
fn xbox_dpad_highlights_the_four_keycap_outlines() {
    let geometry =
        SvgGeometry::from_line_art(GamepadArt::for_model("xbox_360").unwrap().svg).unwrap();
    let directions = [
        (
            "xbox_dpad_up",
            [505.0, 354.0],
            [[505.0, 372.503], [505.0, 339.0]],
        ),
        (
            "xbox_dpad_right",
            [540.0, 389.09],
            [[521.587, 389.09], [555.1, 389.09]],
        ),
        (
            "xbox_dpad_down",
            [505.0, 424.0],
            [[505.0, 405.678], [505.0, 439.2]],
        ),
        (
            "xbox_dpad_left",
            [470.0, 389.09],
            [[488.413, 389.09], [454.9, 389.09]],
        ),
    ];
    for (id, inside, edges) in directions {
        let shape = geometry.shape(&[id.into()], None).unwrap().unwrap();
        let width = geometry.bounds.width;
        let style = theme::controller_style(Palette::default());
        let image = geometry.prepare(style, width, Some(&shape)).unwrap();
        assert!(shape.contains_fill(Point::from(inside)));
        for edge in edges.map(Point::from) {
            let (before, after) = sample(&image, &geometry, edge, width);
            assert_ne!(before, after, "{id} 的边缘缺少描边：{edge:?}");
        }
        for (other, center, _) in directions {
            assert_eq!(shape.contains(Point::from(center)), id == other);
        }
        // 中央、对角和整圆外缘之间的空隙不属于任一方向键帽。
        for outside in [
            [505.0, 389.09],
            [475.0, 360.0],
            [535.0, 360.0],
            [475.0, 419.0],
            [535.0, 419.0],
            [452.0, 389.09],
        ]
        .map(Point::from)
        {
            let (before, after) = sample(&image, &geometry, outside, width);
            assert!(!shape.contains(outside), "{id}: {outside:?}");
            assert_eq!(before, after, "{id}: {outside:?}");
        }
    }
}
