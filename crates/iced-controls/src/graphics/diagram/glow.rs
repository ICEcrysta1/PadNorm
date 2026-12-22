//! SVG 内外发光的模糊、衰减、等高线及流光相位场。

use std::collections::HashMap;
use std::collections::VecDeque;

use resvg::tiny_skia;

use crate::layout::Point;
use crate::style::Color;

// 模糊半径使用双倍分辨率纹理的像素；内外发光共用三次盒式模糊和指数映射。
/// 外发光三次盒式模糊的半径；调大会扩大轮廓向外的扩散范围。
pub(super) const OUTER_BLUR_RADII: [usize; 3] = [17, 18, 18];
/// 外发光在直线边缘处的峰值透明度，范围 0～1；调大会更亮。
pub(super) const OUTER_GLOW_OPACITY: f32 = 0.4;
/// 让外发光覆盖抗锯齿描边，剪影向内退让一个逻辑像素。
pub(super) const GLOW_INSET: usize = 2;
/// 内发光三次盒式模糊的半径；调大会增加向选区内部扩散的宽度。
pub(super) const INNER_BLUR_RADII: [usize; 3] = [14, 14, 15];
/// 内发光在直线边缘处的峰值透明度，范围 0～1；调大会更亮。
const INNER_GLOW_OPACITY: f32 = 0.6;
/// 指数曲线末端的剩余亮度比例，须大于 0 且小于 1；越小，亮度越集中于轮廓。
const FALLOFF_TAIL: f32 = 0.01;
/// 衰减查表的采样数量，须至少为 2；调大可减少插值误差，但增加缓存生成耗时。
const FALLOFF_LUT_SIZE: usize = 256;
/// 从目标线性亮度反算透明度的二分次数；调大提高精度，只影响缓存生成耗时。
const FALLOFF_SOLVE_STEPS: usize = 12;

// 流光空间场精度及跨离散轮廓的平滑参数。
/// 相位网格采样步长，单位为纹理像素；调大可降低生成耗时，但会减少轮廓细节。
const FLOW_PHASE_GRID_STEP: usize = 16;
/// 相位扩散迭代次数；调大可软化离散轮廓间的接缝，同时增加缓存生成耗时。
const FLOW_PHASE_SMOOTHING_STEPS: usize = 32;
/// 在 0～255 模糊场上提取流光路线的等高值；调大会让路线更靠近实体内部。
const FLOW_CONTOUR_LEVEL: f32 = 96.0;

/// 复用光晕的等高线，将闭合轮廓的累计弧长传递到邻近像素。
#[derive(Debug)]
pub(super) struct FlowMap {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) pixels: Vec<[u8; 4]>,
}

// Rgb10a2Unorm 的 RG 存相位向量，B 存衰减表坐标，A 存二值剪影。
// 将零向量精确映射到 (511, 511)，保证没有闭合轮廓时不会产生流光。
fn flow_pixel(phase: [f32; 2], lookup: f32, mask: u8) -> [u8; 4] {
    let [x, y] = phase.map(|v| ((v + 1.0) * 511.0).round() as u32);
    let z = (lookup * 1023.0).round() as u32;
    let alpha = u32::from(mask >> 6);
    (x | y << 10 | z << 20 | alpha << 30).to_le_bytes()
}

#[derive(Debug)]
pub(super) struct GlowMask {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) pixels: Vec<u8>,
}

impl GlowMask {
    // 四角采样会向外偏移，双线性插值再多覆盖一格。只有整片都在剪影内才能省略光晕。
    fn fully_covered(&self, index: usize) -> bool {
        const R: usize = GLOW_INSET + 1;
        let width = self.width as usize;
        let (x, y) = (index % width, index / width);
        self.pixels[index] != 0
            && x >= R
            && x + R < width
            && y >= R
            && y + R < self.height as usize
            && (y - R..=y + R).all(|row| {
                let center = row * width + x;
                self.pixels[center - R..=center + R] == [255; 2 * R + 1]
            })
    }

    pub(super) fn from_alpha(pixmap: &tiny_skia::Pixmap) -> Self {
        Self {
            width: pixmap.width(),
            height: pixmap.height(),
            pixels: pixmap
                .pixels()
                .iter()
                .map(|pixel| if pixel.alpha() == 0 { 0 } else { 255 })
                .collect(),
        }
    }
}

impl FlowMap {
    pub(super) fn inside(&self, index: usize) -> bool {
        self.pixels[index][3] >> 6 != 0
    }

    pub(super) fn sample(&self, index: usize) -> [f32; 3] {
        let pixel = u32::from_le_bytes(self.pixels[index]);
        let [x, y, z] = [0, 10, 20].map(|shift| ((pixel >> shift) & 1023) as f32);
        [x / 511.0 - 1.0, y / 511.0 - 1.0, z / 1023.0]
    }

    pub(super) fn new(mask: &GlowMask) -> Self {
        let width = mask.width as usize;
        let height = mask.height as usize;
        let field = outer_blur_field(mask);
        let contour = glow_contour(&field, width, height);
        let pixel_at = |index: usize, phase| {
            let lookup = if mask.fully_covered(index) {
                0.0
            } else {
                falloff_coordinate(field[index])
            };
            flow_pixel(phase, lookup, mask.pixels[index])
        };
        let mut pixels = Vec::with_capacity(field.len());
        if contour.is_empty() {
            pixels.extend((0..field.len()).map(|index| pixel_at(index, [0.0; 2])));
        } else {
            let perimeter: f32 = contour
                .iter()
                .zip(contour.iter().cycle().skip(1))
                .map(|(a, b)| a.distance(*b))
                .sum();
            // 在低分辨率网格上扩散相位，避免逐个显示像素求解；只在生成纹理时运行。
            let columns = width.div_ceil(FLOW_PHASE_GRID_STEP) + 1;
            let rows = height.div_ceil(FLOW_PHASE_GRID_STEP) + 1;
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
                let index = ((y + FLOW_PHASE_GRID_STEP / 2) / FLOW_PHASE_GRID_STEP) * columns
                    + (x + FLOW_PHASE_GRID_STEP / 2) / FLOW_PHASE_GRID_STEP;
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
            for index in 0..field.len() {
                let x = index % width;
                let y = index / width;
                let base = (y / FLOW_PHASE_GRID_STEP) * columns + x / FLOW_PHASE_GRID_STEP;
                let fx = (x % FLOW_PHASE_GRID_STEP) as f32 / FLOW_PHASE_GRID_STEP as f32;
                let fy = (y % FLOW_PHASE_GRID_STEP) as f32 / FLOW_PHASE_GRID_STEP as f32;
                let phase = std::array::from_fn(|channel| {
                    let top = phases[base][channel] * (1.0 - fx) + phases[base + 1][channel] * fx;
                    let bottom = phases[base + columns][channel] * (1.0 - fx)
                        + phases[base + columns + 1][channel] * fx;
                    top * (1.0 - fy) + bottom * fy
                });
                pixels.push(pixel_at(index, phase));
            }
            // 恢复原始像素上的弧长约束，保持主轮廓的速度和首尾连续性。
            for (index, phase) in seeds {
                pixels[index] = pixel_at(index, phase);
            }
        }
        Self {
            width: mask.width,
            height: mask.height,
            pixels,
        }
    }
}

fn smooth_flow_phases(phases: &mut Vec<[f32; 2]>, fixed: &[bool], columns: usize) {
    // 固定主轮廓边界，对cos/sin做局部调和松弛，软化最近源分区的硬接缝。
    let rows = phases.len() / columns;
    let mut scratch = phases.clone();
    for _ in 0..FLOW_PHASE_SMOOTHING_STEPS {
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

fn glow_contour(field: &[f32], width: usize, height: usize) -> Vec<Point> {
    // 细小或狭长的图形模糊后可能达不到常规等高值，按峰值降低阈值。
    let peak = field.iter().copied().fold(0.0, f32::max);
    if peak == 0.0 {
        return Vec::new();
    }
    let level = if peak > FLOW_CONTOUR_LEVEL {
        FLOW_CONTOUR_LEVEL
    } else {
        peak * 0.5
    };
    let mut nodes: HashMap<usize, (Point, Vec<usize>)> = HashMap::new();
    for y in 0..height - 1 {
        for x in 0..width - 1 {
            let corners = [
                y * width + x,
                y * width + x + 1,
                (y + 1) * width + x + 1,
                (y + 1) * width + x,
            ];
            let inside = corners.map(|index| field[index] >= level);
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
                let t = (level - field[a]) / (field[b] - field[a]);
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
                    == (corners.iter().map(|&i| field[i]).sum::<f32>() / 4.0 >= level) =>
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
            #[expect(
                clippy::expect_used,
                reason = "等高线网格生成闭合环，回到起点前各顶点只访问一次"
            )]
            let (point, neighbors) = nodes.remove(&current).expect("等高线必须闭合");
            route.push(point);
            #[expect(clippy::expect_used, reason = "闭合环中每个顶点恰有两个邻点")]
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
            #[expect(clippy::expect_used, reason = "有面积的闭合轮廓含有顶点")]
            let first = (0..route.len())
                .min_by(|&a, &b| {
                    route[a]
                        .y
                        .total_cmp(&route[b].y)
                        .then(route[a].x.total_cmp(&route[b].x))
                })
                .expect("闭合轮廓至少有一个顶点");
            route.rotate_left(first);
            contour = route;
        }
    }
    contour
}

/// 以直线边缘的模糊响应估计距离，让高于背景的线性亮度按距离指数衰减。
#[expect(
    clippy::disallowed_methods,
    reason = "在两个主题色之间计算 sRGB 混合亮度，不生成界面配色"
)]
pub(super) fn glow_falloff(
    background: Color,
    color: Color,
    radii: [usize; 3],
    peak: f32,
) -> [[f32; 2]; FALLOFF_LUT_SIZE] {
    // 一维卷积与下方二维模糊共用半径，避免用高斯密度误解实体剪影的累积分布。
    let mut kernel = vec![1.0];
    for radius in radii {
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
        let [r, g, b, _] = Color::from_rgb(
            background.r + (color.r - background.r) * alpha,
            background.g + (color.g - background.g) * alpha,
            background.b + (color.b - background.b) * alpha,
        )
        .into_linear();
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let start = luminance(0.0);
    let end = luminance(peak);
    std::array::from_fn(|index| {
        // 二次分布给暗尾更多采样点，避免线性查表把远端提前截断。
        let value = (index as f32 / (FALLOFF_LUT_SIZE - 1) as f32).powi(2) * 255.0;
        let distance = edge.partition_point(|&sample| sample > value);
        let position = if distance == 0 {
            0.0
        } else {
            let previous = edge[distance - 1];
            (distance - 1) as f32 + (previous - value) / (previous - edge[distance])
        };
        // 指数尾端剩余 1% 时收至背景，避免有限纹理边界出现截断亮边。
        let distance = (position / (radius + 1) as f32).clamp(0.0, 1.0);
        let strength = (FALLOFF_TAIL.powf(distance) - FALLOFF_TAIL) / (1.0 - FALLOFF_TAIL);
        let target = start + (end - start) * strength;
        let (mut low, mut high) = (0.0, peak);
        for _ in 0..FALLOFF_SOLVE_STEPS {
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

pub(super) fn silhouette(linework: &tiny_skia::Pixmap) -> GlowMask {
    let width = linework.width() as usize;
    let height = linework.height() as usize;
    let mut mask: Vec<u8> = linework
        .pixels()
        .iter()
        .map(|pixel| u8::from(pixel.alpha() > 0))
        .collect();

    // 沿线稿的透明区域泛洪，保留图形部件之间通向外部的窄缝。
    // 按连续行段标记外部，复用二值蒙版的第三个值。
    let mut queue = VecDeque::new();
    queue.push_back(0);
    while let Some(index) = queue.pop_front() {
        if mask[index] != 0 {
            continue;
        }
        let x = index % width;
        let y = index / width;
        let mut left = x;
        let mut right = x + 1;
        while left > 0 && mask[y * width + left - 1] == 0 {
            left -= 1;
        }
        while right < width && mask[y * width + right] == 0 {
            right += 1;
        }
        mask[y * width + left..y * width + right].fill(2);
        for row in [y.checked_sub(1), (y + 1 < height).then_some(y + 1)]
            .into_iter()
            .flatten()
        {
            let mut previous_empty = false;
            for x in left..right {
                let empty = mask[row * width + x] == 0;
                if empty && !previous_empty {
                    queue.push_back(row * width + x);
                }
                previous_empty = empty;
            }
        }
    }
    for pixel in &mut mask {
        *pixel = if *pixel == 2 { 0 } else { 255 };
    }
    GlowMask {
        width: linework.width(),
        height: linework.height(),
        pixels: mask,
    }
}

/// 流光等高线和外发光共用同一次模糊。
pub(super) fn outer_blur_field(mask: &GlowMask) -> Vec<f32> {
    blur_field(&mask.pixels, mask.width as usize, OUTER_BLUR_RADII)
}

/// 选区内部使用相反方向的同一个模糊场，并以原始覆盖率保留抗锯齿和孔洞。
pub(super) fn render_inner_glow(
    mask: &tiny_skia::Mask,
    background: Color,
    color: Color,
) -> tiny_skia::Pixmap {
    let field = blur_field(mask.data(), mask.width() as usize, INNER_BLUR_RADII);
    let falloff = glow_falloff(background, color, INNER_BLUR_RADII, INNER_GLOW_OPACITY);
    let [red, green, blue, _] = color.into_rgba8();
    #[expect(clippy::expect_used, reason = "像素图复用已构建遮罩的宽高")]
    let mut pixmap = tiny_skia::Pixmap::new(mask.width(), mask.height())
        .expect("内光晕遮罩的尺寸必须能用于创建图像");
    for ((pixel, &coverage), value) in pixmap.pixels_mut().iter_mut().zip(mask.data()).zip(field) {
        let alpha = (sample_falloff(&falloff, falloff_coordinate(255.0 - value))[0]
            * coverage as f32
            * color.a)
            .round() as u8;
        *pixel = tiny_skia::ColorU8::from_rgba(red, green, blue, alpha).premultiply();
    }
    pixmap
}

fn falloff_coordinate(value: f32) -> f32 {
    (value.clamp(0.0, 255.0) / 255.0).sqrt()
}

pub(super) fn sample_falloff(falloff: &[[f32; 2]; FALLOFF_LUT_SIZE], value: f32) -> [f32; 2] {
    let value = value * (FALLOFF_LUT_SIZE - 1) as f32;
    let lower = value as usize;
    let a = falloff[lower];
    let b = falloff[(lower + 1).min(FALLOFF_LUT_SIZE - 1)];
    std::array::from_fn(|channel| a[channel] + (b[channel] - a[channel]) * value.fract())
}

/// 三次可分离盒式模糊，内外发光共用滑动窗口计算。
fn blur_field(alpha: &[u8], width: usize, radii: [usize; 3]) -> Vec<f32> {
    let height = alpha.len() / width;
    let mut field: Vec<f32> = alpha.iter().map(|&value| f32::from(value)).collect();
    let mut scratch = vec![0.0; field.len()];
    for radius in radii {
        for y in 0..height {
            let row = y * width;
            let mut sum: f32 = field[row..row + (radius + 1).min(width)].iter().sum();
            for x in 0..width {
                scratch[row + x] = sum / (2 * radius + 1) as f32;
                if x >= radius {
                    sum -= field[row + x - radius];
                }
                if x + radius + 1 < width {
                    sum += field[row + x + radius + 1];
                }
            }
        }
        for x in 0..width {
            let mut sum: f32 = (0..(radius + 1).min(height))
                .map(|y| scratch[y * width + x])
                .sum();
            for y in 0..height {
                field[y * width + x] = sum / (2 * radius + 1) as f32;
                if y >= radius {
                    sum -= scratch[(y - radius) * width + x];
                }
                if y + radius + 1 < height {
                    sum += scratch[(y + radius + 1) * width + x];
                }
            }
        }
    }
    field
}

#[cfg(test)]
#[path = "../../../tests/src/graphics/diagram/glow_test.rs"]
mod tests;
