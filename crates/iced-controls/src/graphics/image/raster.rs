//! 图标、SVG 图示与配色过渡共用的纹理尺寸、像素转换与图像句柄。

use std::io;

use resvg::tiny_skia;

use crate::layout::Size;
use crate::render::image;

/// 保留亚像素边缘，并限制最终纹理采样的缩小倍率。
pub(in crate::graphics) const TEXTURE_SCALE: f32 = 2.0;

pub(super) fn texture_size(size: Size) -> (u32, u32) {
    (
        (size.width * TEXTURE_SCALE).ceil() as u32,
        (size.height * TEXTURE_SCALE).ceil() as u32,
    )
}

/// 由调用方所属缓存管理像素寿命，保留其渲染路径要求的像素格式。
#[expect(
    clippy::disallowed_methods,
    reason = "生成解码图片及渲染纹理句柄的统一入口"
)]
pub(in crate::graphics) fn rgba_handle(width: u32, height: u32, pixels: Vec<u8>) -> image::Handle {
    image::Handle::from_rgba(width, height, pixels)
}

/// 解码 PNG，生成渲染器使用的直通 RGBA 句柄。
pub fn decode_png(bytes: &[u8]) -> io::Result<image::Handle> {
    let pixmap = tiny_skia::Pixmap::decode_png(bytes).map_err(io::Error::other)?;
    Ok(raster_handle(pixmap, None))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::graphics) enum Tint {
    Solid([u8; 3]),
    WhiteForeground([u8; 3]),
}

pub(in crate::graphics) fn raster_handle(
    pixmap: tiny_skia::Pixmap,
    tint: Option<Tint>,
) -> image::Handle {
    // 栅格化与合成使用预乘颜色，交给渲染器前恢复直通 RGBA。
    let (width, height) = (pixmap.width(), pixmap.height());
    let mut rgba = pixmap.take();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        // 预乘白色的三个通道均等于透明度，直接写入目标颜色以免半透明边缘重复量化。
        let color = match tint {
            Some(Tint::Solid(rgb)) => Some(rgb),
            Some(Tint::WhiteForeground(rgb)) if pixel[3] != 0 && pixel[..3] == [pixel[3]; 3] => {
                Some(rgb)
            }
            _ => None,
        };
        if let Some(color) = color {
            pixel[..3].copy_from_slice(&color);
        } else if pixel[3] != 0 && pixel[3] != 255 {
            #[expect(clippy::expect_used, reason = "Pixmap 的数据为预乘 RGBA")]
            let color =
                tiny_skia::PremultipliedColorU8::from_rgba(pixel[0], pixel[1], pixel[2], pixel[3])
                    .expect("栅格缓冲区必须是预乘颜色")
                    .demultiply();
            *pixel = [color.red(), color.green(), color.blue(), color.alpha()];
        }
    }
    rgba_handle(width, height, rgba)
}

/// 缩小时按输出像素覆盖的面积取样，颜色按透明度加权，保留细线和半透明边缘。
pub(super) fn resize_rgba(
    pixels: &[u8],
    (width, height): (u32, u32),
    (out_w, out_h): (u32, u32),
) -> Vec<u8> {
    let scale_x = f64::from(width) / f64::from(out_w);
    let scale_y = f64::from(height) / f64::from(out_h);
    let area = scale_x * scale_y;
    let mut rgba = Vec::with_capacity(out_w as usize * out_h as usize * 4);
    for y in 0..out_h {
        let top = f64::from(y) * scale_y;
        let bottom = top + scale_y;
        for x in 0..out_w {
            let left = f64::from(x) * scale_x;
            let right = left + scale_x;
            let mut alpha = 0.0;
            let mut rgb = [0.0; 3];
            for sy in top as u32..(bottom.ceil() as u32).min(height) {
                let dy = bottom.min(f64::from(sy + 1)) - top.max(f64::from(sy));
                for sx in left as u32..(right.ceil() as u32).min(width) {
                    let dx = right.min(f64::from(sx + 1)) - left.max(f64::from(sx));
                    let offset = (sy as usize * width as usize + sx as usize) * 4;
                    let weight = f64::from(pixels[offset + 3]) * dx * dy;
                    alpha += weight;
                    for (channel, sum) in rgb.iter_mut().enumerate() {
                        *sum += f64::from(pixels[offset + channel]) * weight;
                    }
                }
            }
            if alpha == 0.0 {
                rgba.extend([0; 4]);
            } else {
                rgba.extend(rgb.map(|sum| (sum / alpha).round() as u8));
                rgba.push((alpha / area).round() as u8);
            }
        }
    }
    rgba
}
