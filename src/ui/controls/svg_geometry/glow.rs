//! 手柄基础外发光、闭合等高线与流光相位场计算。

use std::collections::{HashMap, VecDeque};

use iced::Point;
use resvg::tiny_skia;

const GLOW_BLUR_RADII: [usize; 3] = [26, 27, 27];

/// 复用光晕的等高线，将闭合轮廓的累计弧长传递到邻近像素。
#[derive(Debug)]
pub(super) struct FlowMap {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) pixels: Vec<[f32; 4]>,
}

impl FlowMap {
    pub(super) fn new(field: &[f32], alpha: &[f32], size: (u32, u32)) -> Self {
        let width = size.0 as usize;
        let height = size.1 as usize;
        let contour = glow_contour(field, width, height);
        let mut pixels = vec![[0.0; 4]; width * height];
        if !contour.is_empty() {
            let perimeter: f32 = contour
                .iter()
                .zip(contour.iter().cycle().skip(1))
                .map(|(a, b)| a.distance(*b))
                .sum();
            // 在低分辨率网格上扩散相位，避免逐个显示像素求解；只在生成纹理时运行。
            const STEP: usize = 16;
            let columns = width.div_ceil(STEP) + 1;
            let rows = height.div_ceil(STEP) + 1;
            let mut phases = vec![[f32::NAN; 2]; columns * rows];
            let mut fixed = vec![false; phases.len()];
            let mut seeds = Vec::with_capacity(contour.len());
            let mut queue = VecDeque::new();
            let mut distance = 0.0;
            for (a, b) in contour.iter().zip(contour.iter().cycle().skip(1)) {
                let x = a.x.round() as usize;
                let y = a.y.round() as usize;
                let angle = distance / perimeter * std::f32::consts::TAU;
                let phase = [angle.cos(), angle.sin()];
                seeds.push((y * width + x, phase));
                let index = ((y + STEP / 2) / STEP) * columns + (x + STEP / 2) / STEP;
                if !fixed[index] {
                    fixed[index] = true;
                    phases[index] = phase;
                    queue.push_back(index);
                }
                distance += a.distance(*b);
            }
            while let Some(index) = queue.pop_front() {
                let x = index % columns;
                let y = index / columns;
                for next in [
                    (x > 0).then(|| index - 1),
                    (x + 1 < columns).then(|| index + 1),
                    (y > 0).then(|| index - columns),
                    (y + 1 < rows).then(|| index + columns),
                ]
                .into_iter()
                .flatten()
                {
                    if phases[next][0].is_nan() {
                        phases[next] = phases[index];
                        queue.push_back(next);
                    }
                }
            }
            smooth_flow_phases(&mut phases, &fixed, columns);
            for (index, (pixel, alpha)) in pixels.iter_mut().zip(alpha).enumerate() {
                let x = index % width;
                let y = index / width;
                let base = (y / STEP) * columns + x / STEP;
                let fx = (x % STEP) as f32 / STEP as f32;
                let fy = (y % STEP) as f32 / STEP as f32;
                for channel in 0..2 {
                    let top = phases[base][channel] * (1.0 - fx) + phases[base + 1][channel] * fx;
                    let bottom = phases[base + columns][channel] * (1.0 - fx)
                        + phases[base + columns + 1][channel] * fx;
                    pixel[channel] = top * (1.0 - fy) + bottom * fy;
                }
                pixel[2] = *alpha;
            }
            // 恢复原始像素上的弧长约束，保持主轮廓的速度和首尾连续性。
            for (index, phase) in seeds {
                pixels[index][..2].copy_from_slice(&phase);
            }
        }
        Self {
            width: width as u32,
            height: height as u32,
            pixels,
        }
    }
}

pub(super) fn smooth_flow_phases(phases: &mut Vec<[f32; 2]>, fixed: &[bool], columns: usize) {
    // 固定主轮廓边界，对cos/sin做局部调和松弛，软化最近源分区的硬接缝。
    let rows = phases.len() / columns;
    let mut scratch = phases.clone();
    for _ in 0..32 {
        for (index, value) in scratch.iter_mut().enumerate() {
            if fixed[index] {
                continue;
            }
            let x = index % columns;
            let y = index / columns;
            let mut sum = [0.0; 2];
            let mut count = 0.0;
            for next in [
                (x > 0).then(|| index - 1),
                (x + 1 < columns).then(|| index + 1),
                (y > 0).then(|| index - columns),
                (y + 1 < rows).then(|| index + columns),
            ]
            .into_iter()
            .flatten()
            {
                sum[0] += phases[next][0];
                sum[1] += phases[next][1];
                count += 1.0;
            }
            *value = [sum[0] / count, sum[1] / count];
        }
        std::mem::swap(phases, &mut scratch);
    }
}

pub(super) fn glow_contour(field: &[f32], width: usize, height: usize) -> Vec<Point> {
    // 在模糊后的实体场上取同一等高线，连接线稿间的小断口并保留握把与凹边。
    const LEVEL: f32 = 96.0;
    let mut nodes: HashMap<usize, (Point, Vec<usize>)> = HashMap::new();
    for y in 0..height - 1 {
        for x in 0..width - 1 {
            let corners = [
                y * width + x,
                y * width + x + 1,
                (y + 1) * width + x + 1,
                (y + 1) * width + x,
            ];
            let inside = corners.map(|index| field[index] >= LEVEL);
            if inside.iter().all(|&value| value == inside[0]) {
                continue;
            }
            let mut crossings = Vec::with_capacity(4);
            for (edge, (a, b)) in [(0, 1), (1, 2), (3, 2), (0, 3)].into_iter().enumerate() {
                if inside[a] == inside[b] {
                    continue;
                }
                let a = corners[a];
                let b = corners[b];
                let t = (LEVEL - field[a]) / (field[b] - field[a]);
                let ax = (a % width) as f32;
                let ay = (a / width) as f32;
                let point = Point::new(
                    ax + ((b % width) as f32 - ax) * t,
                    ay + ((b / width) as f32 - ay) * t,
                );
                let id = match edge {
                    0 => 2 * corners[0],
                    1 => 2 * corners[1] + 1,
                    2 => 2 * corners[3],
                    _ => 2 * corners[0] + 1,
                };
                crossings.push((id, point));
            }
            let pairs: &[(usize, usize)] = match crossings.len() {
                2 => &[(0, 1)],
                4 if inside[0]
                    == (corners.iter().map(|&i| field[i]).sum::<f32>() / 4.0 >= LEVEL) =>
                {
                    &[(0, 1), (2, 3)]
                }
                4 => &[(0, 3), (1, 2)],
                _ => &[],
            };
            for &(a, b) in pairs {
                let (a, ap) = crossings[a];
                let (b, bp) = crossings[b];
                nodes.entry(a).or_insert_with(|| (ap, Vec::new())).1.push(b);
                nodes.entry(b).or_insert_with(|| (bp, Vec::new())).1.push(a);
            }
        }
    }
    let mut contour = Vec::new();
    let mut largest_area = 0.0;
    while let Some(&start) = nodes.keys().next() {
        let mut current = start;
        let mut previous = start;
        let mut route = Vec::new();
        loop {
            let (point, neighbors) = nodes.remove(&current).expect("等高线必须闭合");
            route.push(point);
            let next = *neighbors
                .iter()
                .find(|&&next| next != previous)
                .expect("等高线顶点必须有两个邻点");
            if next == start {
                break;
            }
            previous = current;
            current = next;
        }
        let area: f32 = route
            .iter()
            .zip(route.iter().cycle().skip(1))
            .map(|(a, b)| a.x * b.y - b.x * a.y)
            .sum();
        if area.abs() > largest_area {
            largest_area = area.abs();
            if area < 0.0 {
                route.reverse();
            }
            let first = (0..route.len())
                .min_by(|&a, &b| {
                    route[a]
                        .y
                        .total_cmp(&route[b].y)
                        .then(route[a].x.total_cmp(&route[b].x))
                })
                .unwrap();
            route.rotate_left(first);
            contour = route;
        }
    }
    contour
}

/// 以直线边缘的模糊响应估计距离，让高于背景的线性亮度按距离指数衰减。
pub(super) fn glow_falloff(background: iced::Color, color: iced::Color) -> [[f32; 2]; 256] {
    // 一维卷积与下方二维模糊共用半径，避免用高斯密度误解实体剪影的累积分布。
    let mut kernel = vec![1.0];
    for radius in GLOW_BLUR_RADII {
        let mut next = vec![0.0; kernel.len() + 2 * radius];
        for (index, value) in kernel.iter().enumerate() {
            for offset in 0..=2 * radius {
                next[index + offset] += value / (2 * radius + 1) as f32;
            }
        }
        kernel = next;
    }
    let radius = kernel.len() / 2;
    let mut edge = vec![0.0; radius + 2];
    for distance in (0..=radius).rev() {
        edge[distance] = edge[distance + 1] + kernel[radius + distance] * 255.0;
    }
    let luminance = |alpha: f32| {
        // web-colors 在编码后的 sRGB 中混合；求亮度前再解码，不能直接对 alpha 做 gamma。
        let [r, g, b, _] = iced::Color::from_rgb(
            background.r + (color.r - background.r) * alpha,
            background.g + (color.g - background.g) * alpha,
            background.b + (color.b - background.b) * alpha,
        )
        .into_linear();
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    // 保留原先直线边缘约 0.5 * 0.65 的峰值透明度。
    let peak = 0.325;
    let start = luminance(0.0);
    let end = luminance(peak);
    std::array::from_fn(|index| {
        // 二次分布给暗尾更多采样点，避免线性查表把远端提前截断。
        let value = (index as f32).powi(2) / 255.0;
        let distance = edge.partition_point(|&sample| sample > value);
        let position = if distance == 0 {
            0.0
        } else {
            let previous = edge[distance - 1];
            (distance - 1) as f32 + (previous - value) / (previous - edge[distance])
        };
        // 指数尾端剩余 1% 时收至背景，避免有限纹理边界出现截断亮边。
        const TAIL: f32 = 0.01;
        let distance = (position / (radius + 1) as f32).clamp(0.0, 1.0);
        let strength = (TAIL.powf(distance) - TAIL) / (1.0 - TAIL);
        let target = start + (end - start) * strength;
        let (mut low, mut high) = (0.0, peak);
        for _ in 0..12 {
            let middle = (low + high) * 0.5;
            if (luminance(middle) < target) == (end >= start) {
                low = middle;
            } else {
                high = middle;
            }
        }
        if index == 0 {
            [0.0; 2]
        } else {
            // 流光只使用空间衰减，不受基础光晕颜色的亮度反解和量化影响。
            [(low + high) * 0.5, peak * strength]
        }
    })
}

pub(super) fn render_outer_glow(
    linework: &tiny_skia::Pixmap,
) -> (tiny_skia::Pixmap, Vec<f32>, Vec<f32>) {
    let width = linework.width() as usize;
    let height = linework.height() as usize;
    let mut pixmap = tiny_skia::Pixmap::new(linework.width(), linework.height())
        .expect("手柄显示纹理尺寸必须有效");
    let mut mask: Vec<u8> = linework
        .pixels()
        .iter()
        .map(|pixel| u8::from(pixel.alpha() > 0))
        .collect();
    let mut scratch_mask = vec![0; width * height];

    // 闭运算弥合线稿中抗锯齿或端点造成的微小断口，再从外部泛洪，得到实体剪影。
    for dilate in [true, false] {
        for y in 0..height {
            for x in 0..width {
                let range = x.saturating_sub(2)..=(x + 2).min(width - 1);
                scratch_mask[y * width + x] = u8::from(if dilate {
                    range.into_iter().any(|xx| mask[y * width + xx] != 0)
                } else {
                    range.into_iter().all(|xx| mask[y * width + xx] != 0)
                });
            }
        }
        for y in 0..height {
            for x in 0..width {
                let range = y.saturating_sub(2)..=(y + 2).min(height - 1);
                mask[y * width + x] = u8::from(if dilate {
                    range
                        .into_iter()
                        .any(|yy| scratch_mask[yy * width + x] != 0)
                } else {
                    range
                        .into_iter()
                        .all(|yy| scratch_mask[yy * width + x] != 0)
                });
            }
        }
    }
    let mut outside = vec![false; width * height];
    let mut queue = std::collections::VecDeque::new();
    outside[0] = true;
    queue.push_back(0);
    while let Some(index) = queue.pop_front() {
        let x = index % width;
        let y = index / width;
        for next in [
            (x > 0).then(|| index - 1),
            (x + 1 < width).then(|| index + 1),
            (y > 0).then(|| index - width),
            (y + 1 < height).then(|| index + width),
        ]
        .into_iter()
        .flatten()
        {
            if !outside[next] && mask[next] == 0 {
                outside[next] = true;
                queue.push_back(next);
            }
        }
    }

    // 三次盒式模糊保留连续的空间场，滑动窗口避免缩放时按半径逐像素采样。
    let mut blurred: Vec<f32> = outside
        .iter()
        .map(|&outside| if outside { 0.0 } else { 255.0 })
        .collect();
    let mut scratch = vec![0.0; width * height];
    for radius in GLOW_BLUR_RADII {
        for y in 0..height {
            let row = y * width;
            let mut sum: f32 = blurred[row..row + (radius + 1).min(width)].iter().sum();
            for x in 0..width {
                scratch[row + x] = sum / (2 * radius + 1) as f32;
                if x >= radius {
                    sum -= blurred[row + x - radius];
                }
                if x + radius + 1 < width {
                    sum += blurred[row + x + radius + 1];
                }
            }
        }
        for x in 0..width {
            let mut sum: f32 = (0..(radius + 1).min(height))
                .map(|y| scratch[y * width + x])
                .sum();
            for y in 0..height {
                blurred[y * width + x] = sum / (2 * radius + 1) as f32;
                if y >= radius {
                    sum -= scratch[(y - radius) * width + x];
                }
                if y + radius + 1 < height {
                    sum += scratch[(y + radius + 1) * width + x];
                }
            }
        }
    }
    let falloff = glow_falloff(
        crate::ui::theme::background(),
        crate::ui::theme::controller_glow(),
    );
    let mut flow_alpha = scratch;
    let [red, green, blue, _] = crate::ui::theme::controller_glow().into_rgba8();
    for (index, value) in blurred.iter().copied().enumerate() {
        let alpha = if outside[index] {
            let value = (value.clamp(0.0, 255.0) * 255.0).sqrt();
            let lower = value as usize;
            let a = falloff[lower];
            let b = falloff[(lower + 1).min(255)];
            flow_alpha[index] = a[1] + (b[1] - a[1]) * value.fract();
            ((a[0] + (b[0] - a[0]) * value.fract()) * 255.0).round() as u8
        } else {
            flow_alpha[index] = 0.0;
            0
        };
        let pixel = &mut pixmap.data_mut()[index * 4..index * 4 + 4];
        pixel.copy_from_slice(&[
            ((red as u16 * alpha as u16 + 127) / 255) as u8,
            ((green as u16 * alpha as u16 + 127) / 255) as u8,
            ((blue as u16 * alpha as u16 + 127) / 255) as u8,
            alpha,
        ]);
    }
    (pixmap, blurred, flow_alpha)
}
