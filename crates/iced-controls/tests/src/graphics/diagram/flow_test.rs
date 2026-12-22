#![expect(
    clippy::disallowed_methods,
    reason = "GPU 测试使用可控的纹理和 RGB 调色夹具"
)]

use resvg::tiny_skia;

use super::super::glow::outer_blur_field;
use super::super::glow::silhouette;
use super::super::texture::SvgStyle;
use super::*;

#[test]
fn flow_resumes_at_the_frozen_phase_with_or_without_redraws_during_pause() {
    let mut flow = FlowAnimation::default();
    let start = flow.last_frame;
    flow.advance(start + Duration::from_secs(1), AnimationStatus::default());
    let frozen = flow.elapsed;
    // 整次拖窗都没有重绘，松手首帧应保持原位。
    let restored = start + Duration::from_secs(10);
    let mut status = AnimationStatus {
        background: (2, false),
        ..Default::default()
    };
    assert_eq!(
        flow.advance(restored, status),
        Some(restored + FLOW_FRAME_INTERVAL)
    );
    assert_eq!(flow.elapsed, frozen);
    flow.advance(restored + FLOW_FRAME_INTERVAL, status);
    assert_eq!(flow.elapsed, frozen + FLOW_FRAME_INTERVAL);
    // 暂停期间收到重绘也不能推进，恢复时仍要丢弃剩余间隔。
    let before = flow.elapsed;
    status.background = (3, true);
    assert_eq!(
        flow.advance(restored + Duration::from_millis(100), status),
        None
    );
    assert_eq!(flow.elapsed, before);
    status.background = (4, false);
    flow.advance(restored + Duration::from_secs(3), status);
    assert_eq!(flow.elapsed, before);
}

#[test]
fn flow_advances_under_foreground_load() {
    let mut flow = FlowAnimation::default();
    let start = flow.last_frame;
    let status = AnimationStatus::default();
    // 更快的窗口重绘不会推进流光，也不会推迟下一帧。
    for elapsed in [0, 8, 16, 22] {
        assert_eq!(
            flow.advance(start + Duration::from_millis(elapsed), status),
            Some(start + FLOW_FRAME_INTERVAL)
        );
        assert_eq!(flow.elapsed, Duration::ZERO);
    }
    // 前台慢帧仍按实际用时推进。
    for elapsed in [23, 200, 400] {
        flow.advance(start + Duration::from_millis(elapsed), status);
        assert_eq!(flow.elapsed, Duration::from_millis(elapsed));
    }
}

#[test]
fn flow_does_not_catch_up_on_a_delayed_resize_frame() {
    let mut flow = FlowAnimation::default();
    let start = flow.last_frame;
    let mut status = AnimationStatus::default();
    let frame = FLOW_FRAME_INTERVAL;
    flow.advance(start, status);
    let dragging = start + Duration::from_millis(600);
    status.resizing = (1, true);
    flow.advance(dragging, status);
    assert_eq!(flow.elapsed, frame * 2);
    flow.advance(dragging + frame, status);
    assert_eq!(flow.elapsed, frame * 3);
    let released = dragging + Duration::from_millis(500);
    status.resizing = (2, false);
    flow.advance(released, status);
    assert_eq!(flow.elapsed, frame * 5);
    flow.advance(released + Duration::from_millis(200), status);
    assert_eq!(flow.elapsed, frame * 5 + Duration::from_millis(200));
}

#[test]
#[ignore = "需要GPU的描边与外发光合成回归"]
fn glow_reaches_translucent_outline_and_outline_filters_in_premultiplied_color() {
    use crate::Element;
    use crate::layout::Size;
    use crate::render::CoreRenderer as _;
    use crate::render::Layout;
    use crate::render::layout;
    use crate::render::renderer;
    use crate::render::widget::Tree;
    use crate::style::Theme;

    let mut renderer = crate::tests::headless_renderer();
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
    let image = SvgImage {
        map: Arc::new(FlowMap {
            width: extent,
            height: extent,
            pixels: vec![[0; 4]; len],
        }),
        mask: Arc::new(GlowMask {
            width: extent,
            height: extent,
            pixels: mask,
        }),
        base: image::Handle::from_rgba(extent, extent, texture.into_flattened()),
        style: SvgStyle {
            outer_glow: Color::WHITE,
            ..SvgStyle::default()
        },
        highlight: None,
    };
    let mut view: Element<'_, ()> = view(image, size, None);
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
    let runtime =
        <crate::runtime::executor::Default as crate::runtime::executor::Executor>::new().unwrap();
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
        slot: AtomicUsize::new(0),
    };
    let size = crate::layout::Size::new(mask.width, mask.height);
    let viewport = shader::Viewport::with_physical_size(size, 1.0);
    let bounds = Rectangle::with_size(crate::layout::Size::new(
        mask.width as f32,
        mask.height as f32,
    ));
    use crate::render::shader::Primitive as _;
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
        pipeline.falloff.front().unwrap().0,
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
