use super::*;

#[expect(clippy::disallowed_methods, reason = "图像测试使用独立的背景色")]
#[test]
fn flow_falloff_remains_visible_when_base_glow_matches_background() {
    let background = Color::from_rgb8(20, 21, 27);
    let hidden = glow_falloff(background, background, OUTER_BLUR_RADII, OUTER_GLOW_OPACITY);
    let bright = glow_falloff(
        background,
        Color::WHITE,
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
    let mut pixels = vec![0; width * height];
    for y in 20..160 {
        for x in 20..200 {
            if !(80..140).contains(&x) || y < 60 {
                pixels[y * width + x] = 255;
            }
        }
    }
    let mask = GlowMask {
        width: width as u32,
        height: height as u32,
        pixels,
    };
    let contour = glow_contour(&outer_blur_field(&mask), width, height);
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
    let map = FlowMap::new(&mask);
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
