use super::*;
use crate::ui::controls::svg_geometry::glow::{render_outer_glow, silhouette};
use resvg::tiny_skia;

#[test]
#[ignore = "需要GPU的卷积数值回归"]
fn gpu_blur_matches_the_cpu_reference() {
    let runtime = <iced::executor::Default as iced::executor::Executor>::new().unwrap();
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
    let (_, expected, _) = render_outer_glow(&linework);
    let mask = silhouette(&linework);
    let view = upload_texture(
        &device,
        &queue,
        "卷积回归剪影",
        [mask.width, mask.height],
        wgpu::TextureFormat::R8Unorm,
        &mask.pixels,
        1,
    );
    let blurred =
        GlowBlur::new(&device, &queue).render(&device, &queue, &view, [mask.width, mask.height]);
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
            texture: blurred.texture(),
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
