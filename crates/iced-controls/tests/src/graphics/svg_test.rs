#![cfg_attr(
    test,
    expect(clippy::disallowed_macros, reason = "测试输出截图、性能或失败诊断")
)]
#![cfg_attr(
    test,
    expect(
        clippy::disallowed_methods,
        reason = "图像测试使用独立的背景色和纹理夹具"
    )
)]

#[cfg(test)]
use std::time::Instant;

use super::super::flow::FlowAnimation;
use super::*;
#[cfg(test)]
use crate::render::shader;

impl SvgImage {
    pub fn handle(&self) -> image::Handle {
        self.0.image.clone()
    }

    pub fn highlight(&self) -> Option<([u32; 2], &image::Handle)> {
        self.0
            .highlight
            .as_ref()
            .map(|patch| (patch.origin, &patch.image))
    }

    #[cfg(feature = "test-support")]
    pub fn flow_elapsed(tree: &Tree) -> Option<f32> {
        use crate::render::widget::tree::State;

        if let State::Some(state) = &tree.state
            && let Some(flow) = state.downcast_ref::<FlowAnimation>()
        {
            return Some(flow.elapsed.as_secs_f32());
        }
        tree.children.iter().find_map(Self::flow_elapsed)
    }
}

#[cfg(test)]
fn test_style() -> SvgStyle {
    SvgStyle {
        background: Color::from_rgb8(20, 21, 27),
        outer_glow: Color::from_rgb8(98, 110, 171),
        flow: Color::from_rgb8(184, 166, 240),
        foreground: Color::WHITE,
        selection_glow: Color::from_rgb8(98, 110, 171),
        selection_outline: Color::from_rgb8(145, 155, 204),
        ..SvgStyle::default()
    }
}

#[cfg(test)]
const COLORED_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="120">
    <path fill="#2255cc" fill-opacity="0.75" fill-rule="evenodd" d="M10 10H110V110H10Z M45 45H75V75H45Z"/>
</svg>"##;

#[test]
fn software_svg_preserves_alpha_and_animates_contour_and_selection() {
    use crate::render::CoreRenderer as _;
    use crate::render::renderer::Headless;

    let source = br#"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="80">
        <path id="face" fill="blue" fill-opacity="0.5" d="M0 0H80V80H0Z"/>
    </svg>"#;
    let geometry = SvgGeometry::from_svg(source).unwrap();
    let face = geometry.shape(&["face".into()], None).unwrap().unwrap();
    let style = SvgStyle {
        selection_outline: Color::from_rgb8(255, 0, 0),
        ..SvgStyle::default()
    };
    let original = geometry.prepare(style, 80.0, None).unwrap();
    let selected = geometry.prepare(style, 80.0, Some(&face)).unwrap();
    let runtime = iced::executor::Default::new().unwrap();
    let mut renderer = runtime
        .block_on(<Renderer as Headless>::new(
            iced::Font::DEFAULT,
            16.0.into(),
            Some("tiny-skia"),
        ))
        .unwrap();
    assert!(matches!(renderer, Renderer::Secondary(_)));

    let size = Size::new(80.0, 80.0);
    let viewport = Rectangle::with_size(Size::new(101.0, 101.0));
    let mut view: Element<'_, ()> = original.view(size);
    let mut tree = Tree::new(&view);
    let start = Instant::now();
    let mut draw = |view: &mut Element<'_, ()>, seconds| {
        tree.diff(view.as_widget());
        let node = view.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, viewport.size()),
        );
        view.as_widget_mut().update(
            &mut tree,
            &Event::Window(iced::window::Event::RedrawRequested(
                start + Duration::from_secs(seconds),
            )),
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &renderer,
            &mut iced::advanced::clipboard::Null,
            &mut Shell::new(&mut Vec::new()),
            &viewport,
        );
        renderer.reset(viewport);
        view.as_widget().draw(
            &tree,
            &mut renderer,
            &Theme::Dark,
            &renderer::Style {
                text_color: Color::WHITE,
            },
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &viewport,
        );
        Headless::screenshot(&mut renderer, Size::new(101, 101), 1.0, Color::BLACK)
    };
    let plain = draw(&mut view, 0);
    let highlighted = draw(&mut selected.view(size), 0);
    let center = (50 * 101 + 50) * 4;
    assert!(
        (126..=129).contains(&plain[center + 2]),
        "{:?}",
        &plain[center..center + 4]
    );
    assert_eq!(plain[(50 * 101 + 15) * 4 + 2], plain[center + 2]);
    assert_eq!(plain[(50 * 101 + 3) * 4 + 2], 0);
    assert_eq!(plain[center..center + 4], highlighted[center..center + 4]);
    assert!(plain.as_chunks::<4>().0.iter().all(|pixel| pixel[0] == 0));
    assert!(
        highlighted
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[0] > 128)
    );

    let animated = geometry
        .prepare(
            SvgStyle {
                outer_glow: Color::from_rgb8(0, 0, 255),
                flow: Color::from_rgb8(255, 0, 0),
                selection_glow: Color::from_rgb8(0, 255, 0),
                ..SvgStyle::default()
            },
            80.0,
            Some(&face),
        )
        .unwrap();
    let mut view = animated.view(size);
    let bright = draw(&mut view, 1);
    let dim = draw(&mut view, 3);
    let moved = draw(&mut view, 5);
    let pixels = bright.as_chunks::<4>().0;
    assert!(bright[(50 * 101 + 8) * 4 + 2] > 0, "外发光应延伸到图形外");
    assert!(
        pixels
            .iter()
            .zip(dim.as_chunks::<4>().0)
            .any(|(a, b)| a[1] > b[1] + 5),
        "选区内发光应随呼吸变暗"
    );
    assert!(
        pixels
            .iter()
            .zip(moved.as_chunks::<4>().0)
            .any(|(a, b)| a[0].abs_diff(b[0]) > 20),
        "呼吸亮度相同的两帧，流光位置仍应变化"
    );
}

#[test]
fn inner_glow_preserves_the_source_colors_alpha_and_transparent_hole() {
    let geometry = SvgGeometry::from_svg(COLORED_SVG).unwrap();
    let default = SvgStyle::default();
    let original = geometry.prepare(default, 200.0, None).unwrap();
    let styled = geometry
        .prepare(
            SvgStyle {
                inner_glow: Color::from_rgb8(255, 0, 0),
                ..default
            },
            200.0,
            None,
        )
        .unwrap();
    let original = composed_pixels(&original);
    let styled = composed_pixels(&styled);
    let stride = (2.0 * (200.0 + 2.0 * IMAGE_PADDING)) as usize;
    let padding = (2.0 * IMAGE_PADDING) as usize;
    let at = |x, y| 4 * ((padding + y) * stride + padding + x);
    let near = at(4, 200);
    let far = at(50, 50);
    let hole = at(200, 200);
    let [red, green, blue, alpha]: [u8; 4] = original[far..far + 4].try_into().unwrap();
    assert!(red < green && green < blue, "底图保留原来的蓝色");
    assert_eq!(alpha, 191);
    assert_eq!(&styled[far..far + 4], &original[far..far + 4]);
    assert_eq!(styled[hole + 3], 0);
    assert!(styled[near] > original[near], "内发光应改变内缘颜色");
    assert!(
        styled
            .as_chunks::<4>()
            .0
            .iter()
            .zip(original.as_chunks::<4>().0)
            .all(|(glow, plain)| glow[3] == plain[3]),
        "内发光须保留原始覆盖率"
    );
}

#[test]
#[ignore = "需要 GPU 的通用 SVG 独立光效回归"]
fn outer_glow_and_flow_can_be_enabled_independently() {
    use crate::render::CoreRenderer as _;
    use crate::render::renderer::Headless;

    let geometry = SvgGeometry::from_svg(COLORED_SVG).unwrap();
    let mut renderer = crate::tests::headless_renderer();
    let style = SvgStyle::default();
    let mut draw = |style| {
        let image = geometry.prepare(style, 170.0, None).unwrap();
        let size = Size::new(170.0, 170.0);
        let full = (size.width + 2.0 * image.display_padding(size.width)).ceil();
        let bounds = Rectangle::with_size(Size::new(full, full));
        let mut view: Element<'_, ()> = image.view(size);
        let mut tree = Tree::new(&view);
        tree.state.downcast_mut::<FlowAnimation>().elapsed = Duration::from_secs(1);
        let node = view.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, bounds.size()),
        );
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
        Headless::screenshot(
            &mut renderer,
            Size::new(full as u32, full as u32),
            1.0,
            Color::TRANSPARENT,
        )
    };
    let plain = draw(style);
    let outer = draw(SvgStyle {
        outer_glow: Color::from_rgb8(255, 0, 0),
        ..style
    });
    let flow = draw(SvgStyle {
        flow: Color::from_rgb8(0, 255, 0),
        ..style
    });
    let mut has_outer = false;
    let mut has_flow = false;
    for ((plain, outer), flow) in plain
        .as_chunks::<4>()
        .0
        .iter()
        .zip(outer.as_chunks::<4>().0)
        .zip(flow.as_chunks::<4>().0)
    {
        if plain[3] == 0 {
            has_outer |= outer[0] > 10;
            has_flow |= flow[1] > 10;
            assert_eq!(outer[1], 0);
            assert_eq!(flow[0], 0);
        }
    }
    assert!(has_outer && has_flow);
}

#[test]
#[ignore = "需要 GPU 的 SVG 同屏回归"]
fn multiple_svg_views_keep_their_own_textures_and_glow_in_one_frame() {
    use crate::layout::row;
    use crate::render::CoreRenderer as _;
    use crate::render::renderer::Headless;

    let first = SvgGeometry::from_svg(COLORED_SVG).unwrap();
    let second = SvgGeometry::from_svg(
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="120"><circle cx="60" cy="60" r="50" fill="orange"/></svg>"#,
    )
    .unwrap();
    let size = Size::new(160.0, 160.0);
    let prepare = |geometry: &SvgGeometry, outer_glow| {
        geometry
            .prepare(
                SvgStyle {
                    outer_glow,
                    ..SvgStyle::default()
                },
                size.width,
                None,
            )
            .unwrap()
    };
    let left = prepare(&first, Color::from_rgb8(255, 0, 0));
    let right = prepare(&second, Color::from_rgb8(0, 255, 0));
    let tile = (size.width + 2.0 * left.display_padding(size.width)) as u32;
    let mut renderer = crate::tests::headless_renderer();
    let mut render = |mut view: Element<'_, ()>, width| {
        let bounds = Rectangle::with_size(Size::new(width as f32, tile as f32));
        let mut tree = Tree::new(&view);
        let node = view.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, bounds.size()),
        );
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
        Headless::screenshot(
            &mut renderer,
            Size::new(width, tile),
            1.0,
            Color::TRANSPARENT,
        )
    };
    let single_left = render(left.view(size), tile);
    let single_right = render(right.view(size), tile);
    let pair = render(
        row![left.view::<()>(size), right.view::<()>(size)]
            .spacing(0)
            .into(),
        2 * tile,
    );
    let stride = 4 * tile as usize;
    for ((left, right), pair) in single_left
        .chunks_exact(stride)
        .zip(single_right.chunks_exact(stride))
        .zip(pair.chunks_exact(2 * stride))
    {
        assert_eq!(left, &pair[..stride]);
        assert_eq!(right, &pair[stride..]);
    }
}

#[cfg(test)]
fn draw_highlight(
    shape: &SvgShape,
    scale: f32,
    transform: tiny_skia::Transform,
    target: &mut tiny_skia::Pixmap,
    colors: HighlightColors,
) {
    let ([x, y], glow) = shape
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

#[cfg(test)]
fn composed_pixels(image: &SvgImage) -> Vec<u8> {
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

#[cfg(test)]
fn highlight_pixmap(shape: &SvgShape, scale: f32) -> (tiny_skia::Pixmap, Rectangle) {
    let palette = test_style();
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
    use super::super::glow::OUTER_BLUR_RADII;
    use super::super::glow::OUTER_GLOW_OPACITY;
    use super::super::glow::glow_falloff;

    let background = crate::style::Color::from_rgb8(20, 21, 27);
    let hidden = glow_falloff(background, background, OUTER_BLUR_RADII, OUTER_GLOW_OPACITY);
    let bright = glow_falloff(
        background,
        crate::style::Color::WHITE,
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
    let palette = test_style();
    use crate::render::CoreRenderer as _;
    use crate::render::renderer::Headless;

    let mut renderer = crate::tests::headless_renderer();
    for (name, source) in [
        ("圆角矩形", br#"<svg xmlns="http://www.w3.org/2000/svg" width="220" height="140"><rect x="10" y="10" width="200" height="120" rx="25"/></svg>"#.as_slice()),
        ("凹形", br#"<svg xmlns="http://www.w3.org/2000/svg" width="180" height="180"><path d="M10 10H170V170H115V65H65V170H10Z"/></svg>"#.as_slice()),
    ] {
        let geometry = SvgGeometry::from_svg(source).unwrap();
        let generation_started = Instant::now();
        let initial = geometry.prepare(palette, 192.0, None).unwrap();
        let generation_time = generation_started.elapsed();
        let SvgImage(program) = geometry.prepare(palette, FLOW_MAP_WIDTH, None).unwrap();
        assert!(Arc::ptr_eq(&initial.0.map, &program.map));
        let map = &program.map;
        let size = Size::new(map.width as f32 / 2.0, map.height as f32 / 2.0);
        let bounds = Rectangle::with_size(size);
        let empty = image::Handle::from_rgba(
            map.width,
            map.height,
            vec![0; (map.width * map.height * 4) as usize],
        );
        let mut view: Element<'_, ()> = shader(FlowProgram { image: empty, ..program })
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
            tree.state.downcast_mut::<FlowAnimation>().elapsed = Duration::from_secs_f32(elapsed);
            let frame_started = Instant::now();
            renderer.reset(bounds);
            view.as_widget().draw(
                &tree,
                &mut renderer,
                &Theme::Dark,
                &renderer::Style {
                    text_color: crate::style::Color::WHITE,
                },
                Layout::new(&node),
                mouse::Cursor::Unavailable,
                &bounds,
            );
            let pixels = Headless::screenshot(
                &mut renderer,
                Size::new(size.width as u32, size.height as u32),
                1.0,
                crate::style::Color::BLACK,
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
            assert!(weight > 100.0, "{name}的流光不能消失");
            center.x /= weight;
            center.y /= weight;
            if frame <= 60 {
                if let Some(last) = previous {
                    let movement = center.distance(last);
                    assert!(
                        movement > 0.05 && movement < 40.0,
                        "{name}帧{frame}的亮区移动{movement}px，不能停顿或跳角",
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
            "{name}路程图生成={:.2}ms，GPU绘制含回读中位={:.3}ms，P95={:.3}ms",
            generation_time.as_secs_f64() * 1000.0,
            frame_times[frame_times.len() / 2],
            frame_times[frame_times.len() * 95 / 100]
        );
    }
}

#[test]
fn opposite_flow_phases_blend_softly_without_moving_boundary_progress() {
    use super::super::glow::smooth_flow_phases;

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
    use super::super::glow::glow_contour;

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
    use crate::render::CoreRenderer as _;
    use crate::render::renderer::Headless;

    let geometry = SvgGeometry::from_svg(
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><path d="M10 10H90V90H10Z" fill="none" stroke="black" stroke-width="2"/></svg>"#,
    )
    .unwrap();
    let palette = test_style();
    let mut renderer = crate::tests::headless_renderer();
    let size = Size::new(320.0, 320.0);
    let viewport = Size::new(512, 512);
    let bounds = Rectangle::with_size(Size::new(512.0, 512.0));
    let sample = |width, renderer: &mut Renderer| {
        let image = geometry.prepare(palette, width, None).unwrap();
        let padding = image.display_padding(size.width);
        let mut view: Element<'_, ()> = image.view(size);
        let mut tree = Tree::new(&view);
        tree.state.downcast_mut::<FlowAnimation>().elapsed = Duration::from_secs(1);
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
fn nine_palettes_keep_only_the_last_two_textures_and_highlights() {
    let source = br#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><path id="line" d="M10 10L54 54" fill="none" stroke="black"/></svg>"#;
    let geometry = SvgGeometry::from_line_art(source).unwrap();
    let shape = geometry.shape(&["line".into()], None).unwrap().unwrap();
    let prepare = |red| {
        let color = Color::from_rgb8(red, 30, 60);
        geometry
            .prepare(
                SvgStyle {
                    foreground: color,
                    selection_outline: color,
                    ..test_style()
                },
                80.0,
                Some(&shape),
            )
            .unwrap()
    };
    for red in 1..=7 {
        drop(prepare(red));
    }
    let previous = prepare(8);
    let current = prepare(9);
    let ids = |image: &SvgImage| (image.handle().id(), image.highlight().unwrap().1.id());
    {
        let textures = geometry.textures.lock().unwrap();
        assert_eq!(textures.base.len(), 2);
        assert_eq!(textures.highlights.len(), 2);
    }
    assert_eq!(ids(&prepare(8)), ids(&previous));
    geometry.retain_image(&current);
    assert_eq!(ids(&prepare(9)), ids(&current));
    assert_ne!(ids(&prepare(8)), ids(&previous));
}

#[test]
fn selected_strokes_reuse_the_base_and_update_only_the_local_patch() {
    let palette = test_style();
    let source = br#"<svg xmlns="http://www.w3.org/2000/svg" width="180" height="160"><g transform="translate(20.35 17.65) rotate(13)"><path id="first" d="M10.125 10.375L90.875 70.625" fill="none" stroke="black" stroke-width="3"/></g><path id="second" d="M30.25 125.75H140.5" fill="none" stroke="black" stroke-width="3"/></svg>"#;
    let geometry = SvgGeometry::from_line_art(source).unwrap();
    let first = geometry.shape(&["first".into()], None).unwrap().unwrap();
    let second = geometry.shape(&["second".into()], None).unwrap().unwrap();
    for width in [157.25, 313.6, 533.25, 799.75] {
        let base = geometry.prepare(palette, width, None).unwrap().handle();
        let selected = geometry.prepare(palette, width, Some(&first)).unwrap();
        assert_eq!(selected.handle().id(), base.id());
        let (origin, patch) = selected.highlight().unwrap();
        let first_patch = patch.id();
        assert_eq!(
            first_patch,
            geometry
                .prepare(palette, width, Some(&first))
                .unwrap()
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
            highlighted |= *after == palette.selection_outline.into_rgba8();
        }
        assert!(highlighted, "必须使用主题强调色绘制高亮");
        let other = geometry.prepare(palette, width, Some(&second)).unwrap();
        assert_ne!(first_patch, other.highlight().unwrap().1.id());
        assert_eq!(other.handle().id(), base.id());
        let restored = geometry.prepare(palette, width, None).unwrap();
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
    let palette = test_style();
    let source = br#"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="120"><g transform="translate(10 10)"><path id="outline" d="M10 10H90V90H10Z" fill="none" stroke="black" stroke-width="3"/><path d="M20 50H80" fill="none" stroke="black" stroke-width="0.5"/></g></svg>"#;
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
        for source_y in [20.0, 60.0] {
            let center = ((IMAGE_PADDING + (source_y - geometry.bounds.y) * scale) * 2.0) as i32;
            let coverage: f32 = (center - 8..=center + 8)
                .filter(|&y| y >= 0 && y < height as i32)
                .map(|y| {
                    pixels[((y as u32 * pixels_width + x) * 4 + 3) as usize] as f32 / 255.0 / 2.0
                })
                .sum();
            assert!(
                (coverage - 1.25).abs() < 0.05,
                "显示宽度{width}时描边应为1.25px，实际{coverage}px"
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
                outline: Color::WHITE,
                glow: Color::BLACK,
                ..HighlightColors::current(palette)
            },
        );
        let center = ((IMAGE_PADDING + (20.0 - geometry.bounds.y) * scale) * 2.0) as i32;
        let coverage: f32 = (center - 6..=center + 6)
            .map(|y| highlight.pixel(x, y as u32).unwrap().red() as f32 / 255.0 / 2.0)
            .sum();
        assert!((coverage - 1.25).abs() < 0.05, "选中描边实际 {coverage}px");
    }
}

#[test]
fn visible_bounds_follow_svg_transforms() {
    let palette = test_style();
    let source = br#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="200"><g transform="translate(20 30)"><path d="M0 0H100V100H70V40H30V100H0Z"/></g></svg>"#;
    let geometry = SvgGeometry::from_line_art(source).unwrap();
    assert_eq!(
        geometry.bounds,
        Rectangle::new(Point::new(20.0, 30.0), Size::new(100.0, 100.0))
    );
    assert!(geometry.textures.lock().unwrap().base.is_empty());
    let image = geometry.prepare(palette, 100.0, None).unwrap().handle();
    assert_eq!(
        image.id(),
        geometry
            .prepare(palette, 100.0, None)
            .unwrap()
            .handle()
            .id()
    );
    let crate::render::image::Handle::Rgba {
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
        &palette.foreground.into_rgba8()
    );
    // 外光晕由GPU独立绘制，底图只保留SVG及选区，避免重复保存整幅光晕。
    assert_eq!(
        pixels[(((padding + 160) * width + padding + 100) * 4 + 3) as usize],
        0
    );
    assert_ne!(
        image.id(),
        geometry
            .prepare(palette, 200.0, None)
            .unwrap()
            .handle()
            .id()
    );
    assert_eq!(
        image.id(),
        geometry
            .prepare(palette, 100.0, None)
            .unwrap()
            .handle()
            .id(),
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
fn selected_line_art_excludes_nested_contours_but_not_overlaps() {
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="140" height="120">
        <g stroke="black" fill="none">
            <path id="outer" d="M10 10H130V110H90V60H60V110H10Z"/>
            <g transform="translate(26 24)">
                <rect id="inner" width="26" height="48" rx="4"/>
                <circle cx="13" cy="12" r="7"/>
            </g>
            <rect x="80" y="50" width="36" height="40"/>
        </g>
    </svg>"#;
    let geometry = SvgGeometry::from_line_art(svg).unwrap();
    let mut style = test_style();
    style.selection_fill = style.outer_glow.scale_alpha(0.15);
    let prepare = |id: &str| {
        let shape = geometry.shape(&[id.into()], None).unwrap().unwrap();
        geometry
            .prepare(style, geometry.bounds.width, Some(&shape))
            .unwrap()
    };
    let outer = prepare("outer");
    let inner = prepare("inner");
    let image::Handle::Rgba { width, .. } = outer.handle() else {
        panic!()
    };
    let alpha = |image: &SvgImage, x: f32, y: f32| {
        let x = ((IMAGE_PADDING + x - geometry.bounds.x) * TEXTURE_SCALE) as usize;
        let y = ((IMAGE_PADDING + y - geometry.bounds.y) * TEXTURE_SCALE) as usize;
        composed_pixels(image)[(y * width as usize + x) * 4 + 3]
    };
    assert_eq!(alpha(&outer, 39.0, 36.0), 0);
    assert_eq!(alpha(&outer, 39.0, 58.0), 0);
    assert!(alpha(&outer, 100.0, 74.0) > 0, "跨过缺口的图形不属于嵌套");
    assert_eq!(alpha(&inner, 39.0, 36.0), 0);
    assert!(alpha(&inner, 39.0, 58.0) > 0);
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
