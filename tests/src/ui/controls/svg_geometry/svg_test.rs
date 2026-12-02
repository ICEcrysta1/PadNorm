#![expect(clippy::disallowed_macros, reason = "测试输出截图、性能或失败诊断")]
#![expect(
    clippy::disallowed_methods,
    reason = "图像测试使用独立的背景色和纹理夹具"
)]

use std::time::Instant;

use iced_controls::render::image;

use super::super::flow::FlowAnimation;
use super::super::glow::OUTER_BLUR_RADII;
use super::super::glow::OUTER_GLOW_OPACITY;
use super::super::glow::glow_contour;
use super::super::glow::glow_falloff;
use super::super::glow::smooth_flow_phases;
use super::*;
use crate::ui::pages::mapping::GamepadArt;

fn draw_highlight(
    shape: &SvgShape,
    scale: f32,
    transform: tiny_skia::Transform,
    target: &mut tiny_skia::Pixmap,
    colors: HighlightColors,
) {
    let ([x, y], glow) =
        shape.raster_highlight(scale, transform, [target.width(), target.height()], colors);
    target.draw_pixmap(
        x as i32,
        y as i32,
        glow.as_ref(),
        &tiny_skia::PixmapPaint::default(),
        tiny_skia::Transform::identity(),
        None,
    );
}

fn composed_pixels(image: &ControllerImage) -> Vec<u8> {
    let image::Handle::Rgba { width, pixels, .. } = image.handle() else {
        panic!("预期 RGBA 底图");
    };
    let Some((
        [x, y],
        image::Handle::Rgba {
            width: patch_width,
            pixels: patch,
            ..
        },
    )) = image.highlight()
    else {
        return pixels.to_vec();
    };
    let mut pixels = pixels.to_vec();
    let patch_stride = *patch_width as usize * 4;
    for (row, bytes) in patch.chunks_exact(patch_stride).enumerate() {
        let start = ((y as usize + row) * width as usize + x as usize) * 4;
        pixels[start..start + patch_stride].copy_from_slice(bytes);
    }
    pixels
}

fn highlight_pixmap(shape: &SvgShape, scale: f32) -> (tiny_skia::Pixmap, Rectangle) {
    let palette = crate::ui::theme::Palette::default();
    let bounds = shape.display_bounds(scale);
    let mut pixmap = tiny_skia::Pixmap::new(
        (bounds.width * scale * 2.0).ceil() as u32,
        (bounds.height * scale * 2.0).ceil() as u32,
    )
    .unwrap();
    let colors = HighlightColors::current(palette);
    draw_highlight(
        shape,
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
fn flow_falloff_remains_visible_when_base_glow_matches_background() {
    let background = iced_controls::style::Color::from_rgb8(20, 21, 27);
    let hidden = glow_falloff(background, background, OUTER_BLUR_RADII, OUTER_GLOW_OPACITY);
    let bright = glow_falloff(
        background,
        iced_controls::style::Color::WHITE,
        OUTER_BLUR_RADII,
        OUTER_GLOW_OPACITY,
    );
    assert!(
        hidden
            .iter()
            .all(|sample| (sample[0] * 255.0).round() == 0.0)
    );
    assert!(hidden.iter().any(|sample| sample[1] > 0.3));
    for (hidden, bright) in hidden.iter().zip(&bright) {
        assert_eq!(hidden[1], bright[1], "基础光晕配色不能改变流光强度");
    }
}

#[test]
#[ignore = "需要GPU的轮廓流光与循环回归"]
fn contour_flow_moves_continuously_on_the_gpu_and_repeats_without_a_seam() {
    let palette = crate::ui::theme::Palette::default();
    use iced_controls::render::CoreRenderer as _;
    use iced_controls::render::renderer::Headless;

    let runtime = <iced_controls::runtime::executor::Default as iced_controls::runtime::executor::Executor>::new().unwrap();
    let mut renderer = runtime
        .block_on(<Renderer as Headless>::new(
            crate::ui::theme::FONT,
            crate::ui::theme::TEXT_SIZE.into(),
            Some("wgpu"),
        ))
        .unwrap();
    for device in crate::mapping::gamepad::device::models::DEVICES {
        let geometry =
            SvgGeometry::from_svg(GamepadArt::for_model(device.id).unwrap().svg).unwrap();
        let generation_started = Instant::now();
        let ControllerImage(FlowProgram(initial_map, ..)) = geometry.prepare(palette, 192.0, None);
        let generation_time = generation_started.elapsed();
        let ControllerImage(FlowProgram(map, mask, ..)) =
            geometry.prepare(palette, FLOW_MAP_WIDTH, None);
        assert!(Arc::ptr_eq(&initial_map, &map));
        let size = Size::new(map.width as f32 / 2.0, map.height as f32 / 2.0);
        let bounds = Rectangle::with_size(size);
        let empty = image::Handle::from_rgba(
            map.width,
            map.height,
            vec![0; (map.width * map.height * 4) as usize],
        );
        let mut view: Element<'_, ()> = shader(FlowProgram(
            map,
            mask,
            empty,
            palette.controller_flow,
            [palette.background, palette.controller_glow],
            None,
            None,
        ))
        .width(size.width)
        .height(size.height)
        .into();
        let mut tree = Tree::new(&view);
        let node =
            view.as_widget_mut()
                .layout(&mut tree, &renderer, &layout::Limits::new(size, size));
        let mut first = Vec::new();
        let mut previous: Option<Point> = None;
        let mut frame_times = Vec::new();
        for frame in 0..=61 {
            let elapsed = if frame == 61 {
                60.0
            } else {
                frame as f32 * 15.0 / 60.0
            };
            tree.state.downcast_mut::<FlowAnimation>().elapsed = elapsed;
            let frame_started = Instant::now();
            renderer.reset(bounds);
            view.as_widget().draw(
                &tree,
                &mut renderer,
                &Theme::Dark,
                &renderer::Style {
                    text_color: iced_controls::style::Color::WHITE,
                },
                Layout::new(&node),
                mouse::Cursor::Unavailable,
                &bounds,
            );
            let pixels = Headless::screenshot(
                &mut renderer,
                Size::new(size.width as u32, size.height as u32),
                1.0,
                iced_controls::style::Color::BLACK,
            );
            if frame > 1 {
                frame_times.push(frame_started.elapsed().as_secs_f64() * 1000.0);
            }
            let mut weight = 0.0;
            let mut center = Point::ORIGIN;
            for (index, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
                let intensity = pixel[0] as f32 + pixel[1] as f32 + pixel[2] as f32;
                weight += intensity;
                center.x += intensity * (index % size.width as usize) as f32;
                center.y += intensity * (index / size.width as usize) as f32;
            }
            assert!(weight > 100.0, "{} 的流光不能消失", device.id);
            center.x /= weight;
            center.y /= weight;
            if frame <= 60 {
                if let Some(last) = previous {
                    let movement = center.distance(last);
                    assert!(
                        movement > 0.05 && movement < 40.0,
                        "{} 帧{frame}的亮区移动{movement}px，不能停顿或跳角",
                        device.id
                    );
                }
                previous = Some(center);
            }
            if frame == 0 {
                first = pixels.clone();
            }
            if frame == 61 {
                assert!(
                    first.iter().zip(&pixels).all(|(a, b)| a.abs_diff(*b) <= 1),
                    "流光与呼吸的完整周期必须无缝衔接"
                );
            }
        }
        frame_times.sort_by(f64::total_cmp);
        eprintln!(
            "{} 路程图生成={:.2}ms，GPU绘制含回读中位={:.3}ms，P95={:.3}ms",
            device.id,
            generation_time.as_secs_f64() * 1000.0,
            frame_times[frame_times.len() / 2],
            frame_times[frame_times.len() * 95 / 100]
        );
    }
}

#[test]
fn opposite_flow_phases_blend_softly_without_moving_boundary_progress() {
    let (columns, rows) = (33, 5);
    let mut phases = vec![[0.0; 2]; columns * rows];
    let mut fixed = vec![false; phases.len()];
    for (index, phase) in phases.iter_mut().enumerate() {
        let x = index % columns;
        *phase = if x < columns / 2 {
            [1.0, 0.0]
        } else {
            [-1.0, 0.0]
        };
        fixed[index] = x == 0 || x == columns - 1;
    }
    smooth_flow_phases(&mut phases, &fixed, columns);
    for row in phases.chunks_exact(columns) {
        assert_eq!(row[0], [1.0, 0.0]);
        assert_eq!(row[columns - 1], [-1.0, 0.0]);
        assert!(
            row[columns / 2][0].abs() < 0.2,
            "相反方向相遇时必须平滑减弱，不能强制单位化后突然翻转"
        );
        assert!(
            row.windows(2)
                .all(|pair| (pair[0][0] - pair[1][0]).abs() < 0.35),
            "离散区域的硬相位分界必须变成连续过渡"
        );
    }
}

#[test]
fn flow_progress_follows_concave_contour_distance_instead_of_center_angles() {
    let (width, height) = (220, 180);
    let mut field = vec![0.0; width * height];
    for y in 20..160 {
        for x in 20..200 {
            if !(80..140).contains(&x) || y < 60 {
                field[y * width + x] = 255.0;
            }
        }
    }
    let contour = glow_contour(&field, width, height);
    assert!(
        contour
            .iter()
            .any(|point| point.y > 100.0 && (point.x - 80.0).abs() < 2.0),
        "必须沿着凹边走，不能绕中心扫过凹口"
    );
    let perimeter: f32 = contour
        .iter()
        .zip(contour.iter().cycle().skip(1))
        .map(|(a, b)| a.distance(*b))
        .sum();
    let map = FlowMap::new(&field, (width as u32, height as u32));
    let mut distance = 0.0;
    for (a, b) in contour.iter().zip(contour.iter().cycle().skip(1)) {
        assert!(a.distance(*b) < 1.5, "轮廓不能在角落或凹口跳跃");
        let pixel = map.sample(a.y.round() as usize * width + a.x.round() as usize);
        let actual = pixel[1].atan2(pixel[0]) / std::f32::consts::TAU;
        let error = (actual - distance / perimeter + 0.5).rem_euclid(1.0) - 0.5;
        assert!(error.abs() < 2.0 / perimeter, "流光进度必须按真实路程分布");
        distance += a.distance(*b);
    }
}

#[test]
#[ignore = "需要GPU的流光范围缩放回归"]
fn glow_extent_is_independent_of_the_outline_texture_size() {
    use iced_controls::render::CoreRenderer as _;
    use iced_controls::render::renderer::Headless;

    let geometry = SvgGeometry::from_svg(
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><path d="M10 10H90V90H10Z" fill="none" stroke="black" stroke-width="2"/></svg>"#,
    )
    .unwrap();
    let palette = Palette::default();
    let runtime = <iced_controls::runtime::executor::Default as iced_controls::runtime::executor::Executor>::new().unwrap();
    let mut renderer = runtime
        .block_on(<Renderer as Headless>::new(
            crate::ui::theme::FONT,
            crate::ui::theme::TEXT_SIZE.into(),
            Some("wgpu"),
        ))
        .unwrap();
    let size = Size::new(320.0, 320.0);
    let viewport = Size::new(512, 512);
    let bounds = Rectangle::with_size(Size::new(512.0, 512.0));
    let sample = |width, renderer: &mut Renderer| {
        let image = geometry.prepare(palette, width, None);
        let padding = ControllerImage::padding(size.width);
        let mut view: Element<'_, ()> = image.view(size);
        let mut tree = Tree::new(&view);
        tree.state.downcast_mut::<FlowAnimation>().elapsed = 1.0;
        let node = view
            .as_widget_mut()
            .layout(
                &mut tree,
                renderer,
                &layout::Limits::new(Size::ZERO, bounds.size()),
            )
            .move_to(Point::new(96.0 - padding, 96.0 - padding));
        renderer.reset(bounds);
        view.as_widget().draw(
            &tree,
            renderer,
            &Theme::Dark,
            &renderer::Style {
                text_color: Color::WHITE,
            },
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &bounds,
        );
        let pixels = Headless::screenshot(renderer, viewport, 1.0, Color::TRANSPARENT);
        // 在轮廓外采样，排除线稿抗锯齿差异，只比较同一相位的光效。
        let row = 256 * 512;
        pixels[(row + 40) * 4..(row + 92) * 4].to_vec()
    };
    let before = sample(512.0, &mut renderer);
    let after = sample(320.0, &mut renderer);
    assert!(before.as_chunks::<4>().0.iter().any(|pixel| pixel[3] > 20));
    assert!(
        before.iter().zip(&after).all(|(a, b)| a.abs_diff(*b) <= 1),
        "同一个显示尺寸中，切换线稿纹理改变了流光范围"
    );
}

#[test]
#[ignore = "需要GPU的 Xbox 扳机与肩键间隙回归"]
fn xbox_trigger_gaps_keep_the_outer_glow() {
    use iced_controls::render::CoreRenderer as _;
    use iced_controls::render::renderer::Headless;

    let geometry = SvgGeometry::from_svg(GamepadArt::for_model("xbox_360").unwrap().svg).unwrap();
    let mut palette = Palette::default();
    palette.background = Color::BLACK;
    palette.controller_foreground = Color::BLACK;
    palette.controller_flow = Color::BLACK;
    palette.controller_glow = Color::from_rgb8(255, 0, 0);
    let ControllerImage(program) = geometry.prepare(palette, FLOW_MAP_WIDTH, None);
    let (width, height, transform) = geometry.raster(FLOW_MAP_WIDTH);
    let size = Size::new(width as f32 / TEXTURE_SCALE, height as f32 / TEXTURE_SCALE);
    let bounds = Rectangle::with_size(size);
    let runtime = <iced_controls::runtime::executor::Default as iced_controls::runtime::executor::Executor>::new().unwrap();
    let mut renderer = runtime
        .block_on(<Renderer as Headless>::new(
            crate::ui::theme::FONT,
            crate::ui::theme::TEXT_SIZE.into(),
            Some("wgpu"),
        ))
        .unwrap();
    let mut view: Element<'_, ()> = shader(program).width(size.width).height(size.height).into();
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
        TEXTURE_SCALE,
        Color::BLACK,
    );
    for (x, y) in [(756.0, 133.3), (770.4, 135.5), (785.0, 138.9)] {
        for x in [x, 1200.0 - x] {
            let px = (x * transform.sx + transform.tx) as u32;
            let py = (y * transform.sy + transform.ty) as u32;
            let red = pixels[((py * width + px) * 4) as usize];
            assert!(red > 20, "Xbox 扳机与肩键间隙 ({x}, {y}) 失去外发光：{red}");
        }
    }
}

#[test]
fn controller_glow_mask_and_field_follow_each_model_silhouette() {
    let palette = crate::ui::theme::Palette::default();
    for device in crate::mapping::gamepad::device::models::DEVICES {
        let geometry =
            SvgGeometry::from_svg(GamepadArt::for_model(device.id).unwrap().svg).unwrap();
        let ControllerImage(FlowProgram(reference, reference_mask, ..)) =
            geometry.prepare(palette, 192.0, None);
        for width in [192.0, 576.0, 1232.0] {
            let ControllerImage(FlowProgram(flow, mask, ..)) =
                geometry.prepare(palette, width, None);
            assert!(Arc::ptr_eq(&reference, &flow));
            assert!(Arc::ptr_eq(&reference_mask, &mask));
        }
        let mask = reference_mask;
        let scale = FLOW_MAP_WIDTH / geometry.bounds.width;
        assert!(
            mask.pixels == silhouette(&geometry.linework(FLOW_MAP_WIDTH, [255; 3])).pixels,
            "{} 的外发光蒙版必须贴合参考线稿",
            device.id
        );
        let pixels = mask.width;
        let field = outer_blur_field(&mask);
        assert!(
            mask.pixels
                .iter()
                .zip(&field)
                .any(|(&coverage, &value)| coverage == 0 && value >= 1.0),
            "{} 应有外发光",
            device.id
        );
        for (x, y) in [
            (600.0, 250.0),
            if device.is_xbox() {
                (420.0, 90.0)
            } else {
                (380.0, 100.0)
            },
        ] {
            let x = ((IMAGE_PADDING + (x - geometry.bounds.x) * scale) * 2.0) as u32;
            let y = ((IMAGE_PADDING + (y - geometry.bounds.y) * scale) * 2.0) as u32;
            let index = (y * pixels + x) as usize;
            assert_eq!(
                mask.pixels[index], 255,
                "{} 在 ({x}, {y}) 未覆盖手柄内部",
                device.id
            );
        }
        if device.id == "dualsense_edge" {
            for x in [489.0, 711.0] {
                for (y, expected_inside) in [(475.0, true), (500.0, false)] {
                    let px = ((IMAGE_PADDING + (x - geometry.bounds.x) * scale) * 2.0) as u32;
                    let py = ((IMAGE_PADDING + (y - geometry.bounds.y) * scale) * 2.0) as u32;
                    let index = (py * pixels + px) as usize;
                    assert_eq!(
                        mask.pixels[index] != 0,
                        expected_inside,
                        "FN ({x}, {y}) 剪影覆盖错误"
                    );
                    if !expected_inside {
                        assert!(field[index] >= 1.0, "FN ({x}, {y}) 无外发光");
                    }
                }
            }
        }
    }
}

#[test]
fn selected_strokes_reuse_the_base_and_update_only_the_local_patch() {
    let palette = crate::ui::theme::Palette::default();
    let source = br#"<svg xmlns="http://www.w3.org/2000/svg" width="180" height="160"><g transform="translate(20.35 17.65) rotate(13)"><path id="first" d="M10.125 10.375L90.875 70.625" fill="none" stroke="black" stroke-width="3"/></g><path id="second" d="M30.25 125.75H140.5" fill="none" stroke="black" stroke-width="3"/></svg>"#;
    let geometry = SvgGeometry::from_svg(source).unwrap();
    let first = geometry.shape(&["first".into()], None).unwrap().unwrap();
    let second = geometry.shape(&["second".into()], None).unwrap().unwrap();
    for width in [157.25, 313.6, 533.25, 799.75] {
        let base = geometry.prepare(palette, width, None).handle();
        let selected = geometry.prepare(palette, width, Some(&first));
        assert_eq!(selected.handle().id(), base.id());
        let (origin, patch) = selected.highlight().unwrap();
        let first_patch = patch.id();
        assert_eq!(
            first_patch,
            geometry
                .prepare(palette, width, Some(&first))
                .highlight()
                .unwrap()
                .1
                .id()
        );
        let image::Handle::Rgba {
            width: full_width,
            height,
            pixels: original,
            ..
        } = &base
        else {
            panic!("预期 RGBA 底图");
        };
        let image::Handle::Rgba {
            width: patch_width,
            height: patch_height,
            ..
        } = patch
        else {
            panic!("预期 RGBA 高亮");
        };
        assert!(patch_width * patch_height < full_width * height);
        assert!(origin[0] + patch_width <= *full_width && origin[1] + patch_height <= *height);
        let pixels = composed_pixels(&selected);
        let mut highlighted = false;
        for (before, after) in original
            .as_chunks::<4>()
            .0
            .iter()
            .zip(pixels.as_chunks::<4>().0)
        {
            if before[3] == 0 {
                assert!(after[3] <= 1, "宽度{width}时高亮不能偏离原描边");
            }
            highlighted |= *after == palette.blue.into_rgba8();
        }
        assert!(highlighted, "必须使用主题强调色绘制高亮");
        let other = geometry.prepare(palette, width, Some(&second));
        assert_ne!(first_patch, other.highlight().unwrap().1.id());
        assert_eq!(other.handle().id(), base.id());
        let restored = geometry.prepare(palette, width, None);
        assert!(restored.highlight().is_none());
        assert_eq!(restored.handle().id(), base.id());
    }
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
fn outline_width_stays_in_logical_pixels_when_the_controller_scales() {
    let palette = crate::ui::theme::Palette::default();
    let source = br#"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="120"><g transform="translate(10 10)"><path id="outline" d="M10 10H90V90H10Z" fill="none" stroke="black" stroke-width="3"/><path d="M20 50H80" fill="none" stroke="black" stroke-width="1.25"/></g></svg>"#;
    let geometry = SvgGeometry::from_svg(source).unwrap();
    let shape = geometry.shape(&["outline".into()], None).unwrap().unwrap();
    for width in [100.0, 200.0, 500.0, 800.0] {
        let scale = width / geometry.bounds.width;
        let pixels_width = ((width + 2.0 * IMAGE_PADDING) * 2.0).ceil() as u32;
        let height = ((geometry.bounds.height * scale + 2.0 * IMAGE_PADDING) * 2.0).ceil() as u32;
        let mut linework = tiny_skia::Pixmap::new(pixels_width, height).unwrap();
        render_fixed_strokes(
            geometry.tree.root(),
            tiny_skia::Transform::from_row(
                scale * 2.0,
                0.0,
                0.0,
                scale * 2.0,
                (IMAGE_PADDING - geometry.bounds.x * scale) * 2.0,
                (IMAGE_PADDING - geometry.bounds.y * scale) * 2.0,
            ),
            &mut linework,
            [255; 3],
        );
        let pixels = linework.data();
        let x = ((IMAGE_PADDING + (60.0 - geometry.bounds.x) * scale) * 2.0) as u32;
        for (source_y, expected) in [(20.0, 2.0), (60.0, 1.25)] {
            let center = ((IMAGE_PADDING + (source_y - geometry.bounds.y) * scale) * 2.0) as i32;
            let coverage: f32 = (center - 8..=center + 8)
                .filter(|&y| y >= 0 && y < height as i32)
                .map(|y| {
                    pixels[((y as u32 * pixels_width + x) * 4 + 3) as usize] as f32 / 255.0 / 2.0
                })
                .sum();
            assert!(
                (coverage - expected).abs() < 0.05,
                "显示宽度{width}时描边应为{expected}px，实际{coverage}px"
            );
        }
        let transform = tiny_skia::Transform::from_row(
            scale * 2.0,
            0.0,
            0.0,
            scale * 2.0,
            (IMAGE_PADDING - geometry.bounds.x * scale) * 2.0,
            (IMAGE_PADDING - geometry.bounds.y * scale) * 2.0,
        );
        let mut highlight = tiny_skia::Pixmap::new(pixels_width, height).unwrap();
        draw_highlight(
            &shape,
            scale,
            transform,
            &mut highlight,
            HighlightColors {
                outline: [255; 3],
                glow: Color::BLACK,
                ..HighlightColors::current(palette)
            },
        );
        let center = ((IMAGE_PADDING + (20.0 - geometry.bounds.y) * scale) * 2.0) as i32;
        let coverage: f32 = (center - 6..=center + 6)
            .map(|y| highlight.pixel(x, y as u32).unwrap().red() as f32 / 255.0 / 2.0)
            .sum();
        assert!((coverage - 2.0).abs() < 0.05, "选中描边实际 {coverage}px");
    }
}

#[test]
fn dualsense_face_symbols_keep_two_pixel_strokes_at_different_sizes() {
    let palette = crate::ui::theme::Palette::default();
    for device in crate::mapping::gamepad::device::models::DEVICES
        .iter()
        .filter(|device| !device.is_xbox())
    {
        let geometry =
            SvgGeometry::from_svg(GamepadArt::for_model(device.id).unwrap().svg).unwrap();
        for width in [300.0, 600.0, 900.0] {
            let image = geometry.prepare(palette, width, None).handle();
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
                let x = ((IMAGE_PADDING + (x - geometry.bounds.x) * scale) * 2.0) as i32;
                let y = ((IMAGE_PADDING + (y - geometry.bounds.y) * scale) * 2.0) as i32;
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
    let palette = crate::ui::theme::Palette::default();
    for device in crate::mapping::gamepad::device::models::DEVICES
        .iter()
        .filter(|device| !device.is_xbox())
    {
        let (outside_y, top_inside_y) = if device.id == "dualsense_edge" {
            (170.0, 180.0)
        } else {
            (155.0, 164.0)
        };
        let art = GamepadArt::for_model(device.id).unwrap();
        let geometry = SvgGeometry::from_svg(art.svg).unwrap();
        let original: String = std::str::from_utf8(art.svg)
            .unwrap()
            .lines()
            .filter(|line| !line.contains("id=\"touchpad_region\""))
            .map(|line| format!("{line}\n"))
            .collect();
        let original = SvgGeometry::from_svg(original.as_bytes()).unwrap();
        assert_eq!(geometry.bounds, original.bounds);
        let image = geometry.prepare(palette, 600.0, None).handle();
        let original_image = original.prepare(palette, 600.0, None).handle();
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
                let base = geometry.prepare(palette, width, None).handle();
                let selected = geometry.prepare(palette, width, Some(&shape));
                assert_eq!(selected.handle().id(), base.id());
                let image::Handle::Rgba {
                    width: pixels_width,
                    pixels: original,
                    ..
                } = &base
                else {
                    panic!("预期 RGBA 底图");
                };
                let pixels = composed_pixels(&selected);
                let scale = width / geometry.bounds.width;
                for (source_x, highlighted) in [(x, true), (other_x, false)] {
                    let px =
                        ((IMAGE_PADDING + (source_x - geometry.bounds.x) * scale) * 2.0) as u32;
                    let py =
                        ((IMAGE_PADDING + (top_inside_y - geometry.bounds.y) * scale) * 2.0) as u32;
                    let index = ((py * pixels_width + px) * 4) as usize;
                    let color = &pixels[index..index + 4];
                    if highlighted {
                        assert!(
                            color[3] > 0 && color != &original[index..index + 4],
                            "所选半区的上缘必须有高亮"
                        );
                    } else {
                        assert_eq!(
                            color,
                            &original[index..index + 4],
                            "合成纹理不能高亮另一半触摸板"
                        );
                    }
                }
            }
            for scale in [0.25, 0.5, 1.0, 2.0] {
                let (pixmap, bounds) = highlight_pixmap(&shape, scale);
                let inside = pixmap
                    .pixel(
                        ((x - bounds.x) * scale * 2.0) as u32,
                        ((top_inside_y - bounds.y) * scale * 2.0) as u32,
                    )
                    .unwrap();
                assert!(inside.alpha() > 0);
                if bounds.contains(Point::new(x, outside_y)) {
                    assert_eq!(
                        pixmap
                            .pixel(
                                ((x - bounds.x) * scale * 2.0) as u32,
                                ((outside_y - bounds.y) * scale * 2.0) as u32
                            )
                            .unwrap()
                            .alpha(),
                        0,
                        "上缘外不能出现高亮填充"
                    );
                }
            }
        }
    }
}

#[test]
fn visible_bounds_follow_svg_transforms() {
    let palette = crate::ui::theme::Palette::default();
    let source = br#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="200"><g transform="translate(20 30)"><path d="M0 0H100V100H70V40H30V100H0Z"/></g></svg>"#;
    let geometry = SvgGeometry::from_svg(source).unwrap();
    assert_eq!(
        geometry.bounds,
        Rectangle::new(Point::new(20.0, 30.0), Size::new(100.0, 100.0))
    );
    assert!(geometry.textures.lock().unwrap().base.is_empty());
    let image = geometry.prepare(palette, 100.0, None).handle();
    assert_eq!(
        image.id(),
        geometry.prepare(palette, 100.0, None).handle().id()
    );
    let iced_controls::render::image::Handle::Rgba {
        width,
        height,
        pixels,
        ..
    } = &image
    else {
        panic!("手柄纹理必须使用已解码 RGBA");
    };
    let padding = (IMAGE_PADDING * 2.0) as u32;
    assert_eq!((*width, *height), (200 + 2 * padding, 200 + 2 * padding));
    let filled = (((padding + 26) * width + padding + 26) * 4) as usize;
    assert_eq!(
        &pixels[filled..filled + 4],
        &palette.controller_foreground.into_rgba8()
    );
    // 外光晕由GPU独立绘制，底图只保留SVG及选区，避免重复保存整幅光晕。
    assert_eq!(
        pixels[(((padding + 160) * width + padding + 100) * 4 + 3) as usize],
        0
    );
    assert_ne!(
        image.id(),
        geometry.prepare(palette, 200.0, None).handle().id()
    );
    assert_eq!(
        image.id(),
        geometry.prepare(palette, 100.0, None).handle().id(),
        "返回上一分档应复用底图"
    );
    assert!(
        SvgGeometry::from_svg(
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"/>"#
        )
        .is_err()
    );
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
        .shape(&["pad".into()], Some(HorizontalHalf::Left))
        .unwrap()
        .unwrap();
    let right = geometry
        .shape(&["pad".into()], Some(HorizontalHalf::Right))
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

#[test]
fn shoulder_highlights_follow_the_controller_top_edge() {
    for (model, anchor, body) in [
        ("xbox_360", [420.0, 151.0], [410.0, 169.0]),
        ("dualsense_5", [381.141, 172.060], [382.25, 180.75]),
        ("dualsense_edge", [381.141, 172.060], [385.75, 180.25]),
    ] {
        let geometry = SvgGeometry::from_svg(GamepadArt::for_model(model).unwrap().svg).unwrap();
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

            let (pixmap, bounds) = highlight_pixmap(&shape, 1.0);
            let alpha = |point: Point| {
                if !bounds.contains(point) {
                    return 0;
                }
                let x = ((point.x - bounds.x) * 2.0) as u32;
                let y = ((point.y - bounds.y) * 2.0) as u32;
                pixmap
                    .pixel(x, y)
                    .map_or(0, tiny_skia::PremultipliedColorU8::alpha)
            };
            assert!(alpha(inside) > 0, "{model} {id} 缺少选中高亮");
            // 机身采样往里移开描边宽度，检查内发光有无越界。
            assert_eq!(
                alpha(body + iced_controls::layout::Vector::new(0.0, 3.0)),
                0,
                "{model} {id}"
            );
        }
    }
}

#[test]
fn xbox_dpad_highlights_the_four_keycap_outlines() {
    let geometry = SvgGeometry::from_svg(GamepadArt::for_model("xbox_360").unwrap().svg).unwrap();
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
        let (pixmap, bounds) = highlight_pixmap(&shape, 1.0);
        let alpha = |point: Point| {
            if !bounds.contains(point) {
                return 0;
            }
            let x = ((point.x - bounds.x) * 2.0) as u32;
            let y = ((point.y - bounds.y) * 2.0) as u32;
            pixmap
                .pixel(x, y)
                .map_or(0, tiny_skia::PremultipliedColorU8::alpha)
        };
        assert!(shape.contains_fill(Point::from(inside)));
        for edge in edges.map(Point::from) {
            assert!(alpha(edge) >= 128, "{id} 的边缘缺少描边：{edge:?}");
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
            assert!(
                !shape.contains(outside) && alpha(outside) == 0,
                "{id}: {outside:?}"
            );
        }
    }
}
