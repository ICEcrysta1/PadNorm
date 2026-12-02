#![expect(
    clippy::disallowed_methods,
    reason = "GPU 测试使用可控的纹理和 RGB 调色夹具"
)]

use resvg::tiny_skia;

use super::*;
use crate::ui::controls::svg_geometry::glow::outer_blur_field;
use crate::ui::controls::svg_geometry::glow::silhouette;

// 后台态是全局量，两个相关测试须串行，避免并行翻转代数互相干扰。
static BACKGROUND_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// 后台（最小化或前台全屏）冻结当前帧、不推进相位也不请求新帧；恢复可见后从
/// 冻结相位续播。重点覆盖最小化期间无重绘投递的边界：恢复首帧不得把整段后台
/// 时长计入相位。仅失焦但并排可见不属于后台，动画继续。
#[test]
fn flow_freezes_in_background_and_resumes_when_visible() {
    use iced_controls::render::shader::Program;
    let _guard = BACKGROUND_LOCK.lock().unwrap();
    let program = FlowProgram(
        Arc::new(FlowMap {
            width: 1,
            height: 1,
            pixels: vec![[0, 0, 0, 0]],
        }),
        Arc::new(GlowMask {
            width: 1,
            height: 1,
            pixels: vec![0],
        }),
        image::Handle::from_rgba(1, 1, vec![0, 0, 0, 0]),
        Color::WHITE,
        [Color::BLACK, Color::WHITE],
        None,
        None,
    );
    crate::ui::window::set_background(false);
    let mut state = FlowAnimation::default();
    let bounds = Rectangle::default();
    let cursor = mouse::Cursor::Unavailable;
    let now = Instant::now();
    let redraw = |at: Instant| Event::Window(window::Event::RedrawRequested(at));
    let act = |state: &mut FlowAnimation, event: &Event| {
        Program::<()>::update(&program, state, event, bounds, cursor)
    };

    // 正常播放一帧，记录冻结相位。
    assert!(act(&mut state, &redraw(now)).is_some());
    let frozen = state.elapsed;

    // 进入后台后完全不投递重绘（模拟最小化），期间不调用 update；恢复时相位须
    // 从冻结处续播，而不是跳变整个后台时长。
    crate::ui::window::set_background(true);
    crate::ui::window::set_background(false);
    let restored = now + Duration::from_secs(10);
    assert!(act(&mut state, &redraw(restored)).is_some());
    assert!(
        (state.elapsed - frozen).abs() < 0.05,
        "恢复后相位跳变：{frozen} -> {}",
        state.elapsed
    );

    // 恢复后继续逐帧推进。
    assert!(act(&mut state, &redraw(restored + Duration::from_millis(16))).is_some());
    assert!(state.elapsed > frozen);

    // 后台期间若有重绘投递，冻结且不推进相位、不请求新帧。
    let before = state.elapsed;
    crate::ui::window::set_background(true);
    assert!(act(&mut state, &redraw(restored + Duration::from_millis(100))).is_none());
    assert_eq!(state.elapsed, before);
    crate::ui::window::set_background(false);
}

/// 前台高负载导致帧间隔很大（如 5FPS）时，只要没经历过后台，相位须照常按墙钟
/// 推进，不能被当成后台恢复而冻结。
#[test]
fn flow_advances_under_foreground_load() {
    use iced_controls::render::shader::Program;
    let _guard = BACKGROUND_LOCK.lock().unwrap();
    let program = FlowProgram(
        Arc::new(FlowMap {
            width: 1,
            height: 1,
            pixels: vec![[0, 0, 0, 0]],
        }),
        Arc::new(GlowMask {
            width: 1,
            height: 1,
            pixels: vec![0],
        }),
        image::Handle::from_rgba(1, 1, vec![0, 0, 0, 0]),
        Color::WHITE,
        [Color::BLACK, Color::WHITE],
        None,
        None,
    );
    crate::ui::window::set_background(false);
    let mut state = FlowAnimation::default();
    let bounds = Rectangle::default();
    let cursor = mouse::Cursor::Unavailable;
    let now = Instant::now();
    let redraw = |at: Instant| Event::Window(window::Event::RedrawRequested(at));
    let act = |state: &mut FlowAnimation, event: &Event| {
        Program::<()>::update(&program, state, event, bounds, cursor)
    };
    assert!(act(&mut state, &redraw(now)).is_some());
    let first = state.elapsed;
    // 200ms 一帧（5FPS），远超正常帧间隔，但无后台翻转，动画继续推进。
    assert!(act(&mut state, &redraw(now + Duration::from_millis(200))).is_some());
    assert!(state.elapsed > first, "前台慢帧不应冻结动画");
    assert!(act(&mut state, &redraw(now + Duration::from_millis(400))).is_some());
    assert!(state.elapsed > first + 0.1);
    crate::ui::window::set_background(false);
}

#[test]
fn flow_does_not_catch_up_on_a_delayed_resize_frame() {
    let mut flow = FlowAnimation::default();
    let start = flow.start;
    let background = (flow.background_gen, false);
    let generation = flow.resize_gen;
    assert!(flow.advance(start, background, (generation, false)));

    let dragging = start + Duration::from_millis(600);
    assert!(flow.advance(dragging, background, (generation + 1, true)));
    assert!((flow.elapsed - 0.032).abs() < 0.001);
    assert!(flow.advance(
        dragging + Duration::from_millis(16),
        background,
        (generation + 1, true)
    ));
    assert!((flow.elapsed - 0.048).abs() < 0.001);

    let released = dragging + Duration::from_millis(500);
    assert!(flow.advance(released, background, (generation + 2, false)));
    assert!((flow.elapsed - 0.080).abs() < 0.001);
    assert!(flow.advance(
        released + Duration::from_millis(200),
        background,
        (generation + 2, false)
    ));
    assert!((flow.elapsed - 0.280).abs() < 0.001);
}

#[test]
#[ignore = "需要GPU的描边与外发光合成回归"]
fn glow_reaches_translucent_outline_and_outline_filters_in_premultiplied_color() {
    use iced_controls::Element;
    use iced_controls::layout::Size;
    use iced_controls::render::CoreRenderer as _;
    use iced_controls::render::Layout;
    use iced_controls::render::Renderer;
    use iced_controls::render::layout;
    use iced_controls::render::renderer;
    use iced_controls::render::widget::Tree;
    use iced_controls::style::Theme;

    let runtime = <iced_controls::runtime::executor::Default as iced_controls::runtime::executor::Executor>::new().unwrap();
    let mut renderer = runtime
        .block_on(<Renderer as renderer::Headless>::new(
            crate::ui::theme::FONT,
            crate::ui::theme::TEXT_SIZE.into(),
            Some("wgpu"),
        ))
        .unwrap();
    let width = 360;
    let len = width * width;
    let mut mask = vec![0; len];
    for row in mask.chunks_exact_mut(width).skip(84).take(192) {
        row[84..276].fill(255);
    }
    let mut texture = vec![[0; 4]; len];
    texture[0] = [255; 4];
    texture[180 * width + 84] = [32; 4];
    let extent = width as u32;
    let size = Size::new(width as f32, width as f32);
    let bounds = Rectangle::with_size(size);
    let palette = crate::ui::theme::Palette::default();
    let mut view: Element<'_, ()> = shader::Shader::new(FlowProgram(
        Arc::new(FlowMap {
            width: extent,
            height: extent,
            pixels: vec![[0; 4]; len],
        }),
        Arc::new(GlowMask {
            width: extent,
            height: extent,
            pixels: mask,
        }),
        image::Handle::from_rgba(extent, extent, texture.into_flattened()),
        palette.controller_flow,
        [palette.background, palette.controller_glow],
        None,
        None,
    ))
    .width(size.width)
    .height(size.height)
    .into();
    let mut tree = Tree::new(&view);
    let node = view
        .as_widget_mut()
        .layout(&mut tree, &renderer, &layout::Limits::new(size, size));
    let mut screenshot = |scale: f32| {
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
        renderer::Headless::screenshot(
            &mut renderer,
            Size::new((size.width * scale) as u32, (size.height * scale) as u32),
            scale,
            Color::TRANSPARENT,
        )
    };
    let native = screenshot(1.0);
    let alpha = |x| native[(180 * width + x) * 4 + 3];
    assert!(alpha(83) > 40, "轮廓外必须有光晕");
    assert!(alpha(84) > 55, "光晕必须延伸到半透明描边下方");
    assert_eq!(alpha(90), 0, "光晕不能进入实体内部");

    let scaled = screenshot(1.5);
    let edge = &scaled[4..8];
    assert!((1..254).contains(&edge[3]), "应采到轮廓的插值像素");
    assert!(
        edge[..3]
            .iter()
            .all(|channel| channel.abs_diff(edge[3]) <= 1),
        "缩放时白色描边的预乘颜色应保持与覆盖率一致，实际为 {edge:?}"
    );
}

#[test]
#[ignore = "需要GPU的卷积数值回归"]
fn gpu_blur_matches_the_cpu_reference() {
    let runtime = <iced_controls::runtime::executor::Default as iced_controls::runtime::executor::Executor>::new().unwrap();
    let (device, queue) = runtime.block_on(async {
        let instance = wgpu::Instance::default();
        let adapter = instance.request_adapter(&Default::default()).await.unwrap();
        adapter.request_device(&Default::default()).await.unwrap()
    });
    let mut linework = tiny_skia::Pixmap::new(144, 122).unwrap();
    let mut paint = tiny_skia::Paint::default();
    paint.set_color(tiny_skia::Color::WHITE);
    linework.fill_rect(
        tiny_skia::Rect::from_xywh(25.0, 15.0, 94.0, 86.0).unwrap(),
        &paint,
        tiny_skia::Transform::identity(),
        None,
    );
    let mask = Arc::new(silhouette(&linework));
    let expected = outer_blur_field(&mask);
    let mut pipeline =
        <FlowPipeline as shader::Pipeline>::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
    let mut primitive = FlowPrimitive {
        map: Arc::new(FlowMap::new(&expected, (mask.width, mask.height))),
        mask: mask.clone(),
        image: image::Handle::from_rgba(1, 1, vec![0; 4]),
        highlight: None,
        color: [1.0; 4],
        falloff_colors: [Color::BLACK, Color::WHITE],
        phase: 0.0,
        breath: 1.0,
        visible_uv: [1.0; 2],
    };
    let size = iced_controls::layout::Size::new(mask.width, mask.height);
    let viewport = shader::Viewport::with_physical_size(size, 1.0);
    let bounds = Rectangle::with_size(iced_controls::layout::Size::new(
        mask.width as f32,
        mask.height as f32,
    ));
    use iced_controls::render::shader::Primitive as _;
    primitive.prepare(&mut pipeline, &device, &queue, &bounds, &viewport);
    let loaded = pipeline.loaded.front().unwrap();
    let uploaded_mask = loaded.mask_view.texture().clone();
    let blurred = loaded.blurred.texture().clone();
    primitive.falloff_colors[1] = Color::from_rgb8(0x21, 0x43, 0x65);
    primitive.mask = Arc::new(GlowMask {
        width: mask.width,
        height: mask.height,
        pixels: vec![0; mask.pixels.len()],
    });
    primitive.prepare(&mut pipeline, &device, &queue, &bounds, &viewport);
    assert_ne!(
        pipeline.loaded.front().unwrap().mask_view.texture(),
        &uploaded_mask
    );
    primitive.mask = mask.clone();
    primitive.prepare(&mut pipeline, &device, &queue, &bounds, &viewport);
    let loaded = pipeline.loaded.front().unwrap();
    assert_eq!(loaded.mask_view.texture(), &uploaded_mask);
    assert_eq!(loaded.blurred.texture(), &blurred);
    assert_eq!(
        pipeline.falloff.as_ref().unwrap().0,
        primitive.falloff_colors
    );
    let row_bytes = (mask.width * 4).div_ceil(256) * 256;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (row_bytes * mask.height) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &blurred,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row_bytes),
                rows_per_image: Some(mask.height),
            },
        },
        wgpu::Extent3d {
            width: mask.width,
            height: mask.height,
            depth_or_array_layers: 1,
        },
    );
    let submission = queue.submit([encoder.finish()]);
    let (sender, receiver) = std::sync::mpsc::channel();
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            sender.send(result).unwrap();
        });
    device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: None,
        })
        .unwrap();
    receiver.recv().unwrap().unwrap();
    let data = buffer.slice(..).get_mapped_range();
    for y in 0..mask.height as usize {
        for x in 0..mask.width as usize {
            let offset = y * row_bytes as usize + x * 4;
            let actual = f32::from_le_bytes(data[offset..offset + 4].try_into().unwrap()) * 255.0;
            assert!(
                (actual - expected[y * mask.width as usize + x]).abs() < 0.01,
                "GPU卷积在({x},{y})偏离CPU参考"
            );
        }
    }
}
