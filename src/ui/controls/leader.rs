//! 公共引线路由：直角骨架最大化 45° 倒角，按钮为硬障碍，已有连线参与避让。

use std::{cmp::Reverse, collections::BinaryHeap};

use iced::{Point, Rectangle};

#[derive(Clone, Copy, Debug)]
pub(in crate::ui) enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    fn local(self, point: Point) -> Point {
        match self {
            Self::Right => point,
            Self::Left => Point::new(-point.x, point.y),
            Self::Top => Point::new(-point.y, point.x),
            Self::Bottom => Point::new(point.y, point.x),
        }
    }

    fn world(self, point: Point) -> Point {
        match self {
            Self::Right => point,
            Self::Left => Point::new(-point.x, point.y),
            Self::Top => Point::new(point.y, -point.x),
            Self::Bottom => Point::new(point.y, point.x),
        }
    }
}

const EPSILON: f32 = 0.02;

#[derive(Clone, Copy, Debug)]
pub(in crate::ui) enum Obstacle {
    Rectangle(Rectangle),
    Circle { center: Point, radius: f32 },
}

impl Obstacle {
    pub(in crate::ui) fn bounds(self) -> Rectangle {
        match self {
            Self::Rectangle(bounds) => bounds,
            Self::Circle { center, radius } => Rectangle {
                x: center.x - radius,
                y: center.y - radius,
                width: 2.0 * radius,
                height: 2.0 * radius,
            },
        }
    }

    pub(in crate::ui) fn hits(self, a: Point, b: Point) -> bool {
        match self {
            Self::Rectangle(bounds) => hits_rectangle(a, b, bounds),
            Self::Circle { center, radius } => {
                let delta = b - a;
                let length_squared = delta.x * delta.x + delta.y * delta.y;
                let offset = center - a;
                let t = if length_squared > 0.0 {
                    ((offset.x * delta.x + offset.y * delta.y) / length_squared).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let nearest = a + delta * t;
                let distance = nearest - center;
                distance.x * distance.x + distance.y * distance.y < radius * radius
            }
        }
    }
}

/// 起终点、按钮障碍与已有路径必须使用同一坐标系。
/// 调用方排除起点自身的按钮，以及与它共用起点的路径。
/// 优先沿终点方向垂直出发，再以最大可行 45° 倒角接水平尾段。
/// 此模板无解时才水平出发或使用直角骨架；按钮不可穿越、共线不可重合，交叉允许。
/// 若按钮布局阻断所有通道，返回空路径，不用穿过按钮的线掩盖布局问题。
pub(in crate::ui) fn route(
    start: Point,
    end: Point,
    side: Side,
    obstacles: &[Obstacle],
    occupied: &[Vec<Point>],
) -> Vec<Point> {
    let start = side.local(start);
    let end = side.local(end);
    if end.x <= start.x {
        return Vec::new();
    }
    // 路径保留在起终点的水平行程内；纵向绕行仍需避开沿途的全部障碍。
    let obstacles: Vec<_> = obstacles
        .iter()
        .map(|obstacle| {
            if let Obstacle::Circle { center, radius } = *obstacle {
                return Obstacle::Circle {
                    center: side.local(center),
                    radius,
                };
            }
            let rect = obstacle.bounds();
            let a = side.local(rect.position());
            let b = side.local(Point::new(rect.x + rect.width, rect.y + rect.height));
            Obstacle::Rectangle(Rectangle {
                x: a.x.min(b.x),
                y: a.y.min(b.y),
                width: (a.x - b.x).abs(),
                height: (a.y - b.y).abs(),
            })
        })
        .filter(|obstacle| {
            let r = obstacle.bounds();
            r.x < end.x && r.x + r.width > start.x
        })
        .collect();
    let occupied: Vec<Vec<_>> = occupied
        .iter()
        .map(|line| line.iter().map(|&p| side.local(p)).collect())
        .filter(|line: &Vec<Point>| {
            line.windows(2).any(|pair| {
                pair[0].x.min(pair[1].x) <= end.x + 0.001
                    && pair[0].x.max(pair[1].x) >= start.x - 0.001
            })
        })
        .collect();
    let scene = Scene {
        obstacles: &obstacles,
        occupied: &occupied,
    };

    let span = end.x - start.x;
    let dy = end.y - start.y;
    let direction = if dy < 0.0 { -1.0 } else { 1.0 };
    let tail = 24.0_f32.min(span / 2.0);
    let tail_start = Point::new(end.x - tail, end.y);
    // 尾段独立保留，后续倒角和骨架都不能让斜线直接抵达按钮。
    if !scene.clear(&[tail_start, end]) {
        return Vec::new();
    }
    if dy == 0.0 && scene.clear(&[start, end]) {
        return vec![side.world(start), side.world(end)];
    }
    // 最大倒角可行时无需收集、排序其它候选；它已经是此模板的最短路径。
    let limit = dy.abs().min(span - tail);
    let direct = simplify(vec![
        start,
        Point::new(start.x, end.y - direction * limit),
        Point::new(start.x + limit, end.y),
        end,
    ]);
    if scene.clear(&direct) {
        return direct.into_iter().map(|point| side.world(point)).collect();
    }
    // 按障碍边界与圆的切线支撑点枚举候选，避免逐像素缩小倒角。
    let vertices = scene.vertices(true);
    let mut radii = vec![0.0, limit];
    for p in &vertices {
        radii.extend([
            p.x - start.x,
            direction * (end.y - p.y),
            p.x - start.x + direction * (end.y - p.y),
        ]);
    }
    // 半径不超过纵向差，首段始终朝终点方向，不允许反向或越过终点再折返。
    // 在此区间内半径越大路径越短，可行后立即返回，不让 H-D-H 抢占。
    for radius in candidates(radii, 0.0, limit).into_iter().rev() {
        let points = simplify(vec![
            start,
            Point::new(start.x, end.y - direction * radius),
            Point::new(start.x + radius, end.y),
            end,
        ]);
        if scene.clear(&points) {
            return points.into_iter().map(|point| side.world(point)).collect();
        }
    }
    let diagonal = dy.abs();
    let departure_limit = span - tail - diagonal;
    if departure_limit >= 0.0 && diagonal > 0.0 {
        let mut departures = vec![0.0, departure_limit];
        for p in &vertices {
            departures.extend([
                p.x - start.x,
                p.x - start.x - diagonal,
                p.x - start.x - direction * (p.y - start.y),
            ]);
        }
        for offset in candidates(departures, 0.0, departure_limit) {
            let a = Point::new(start.x + offset, start.y);
            let b = Point::new(a.x + diagonal, end.y);
            let points = simplify(vec![start, a, b, end]);
            if scene.clear(&points) {
                return points.into_iter().map(|point| side.world(point)).collect();
            }
        }
    }
    // 三段路径确实无解时才增加直角避让段；交叉不构成绕路理由。
    if let Some(points) = scene.rectangular(start, tail_start) {
        let mut points = scene.chamfer(points);
        points.push(end);
        let points = simplify(points);
        if scene.clear(&points) {
            return points.into_iter().map(|point| side.world(point)).collect();
        }
    }
    Vec::new()
}

struct Scene<'a> {
    obstacles: &'a [Obstacle],
    occupied: &'a [Vec<Point>],
}

impl Scene<'_> {
    fn vertices(&self, circle_tangents: bool) -> Vec<Point> {
        let mut points = Vec::new();
        for obstacle in self.obstacles {
            let r = obstacle.bounds();
            points.extend([
                r.position(),
                Point::new(r.x + r.width, r.y),
                Point::new(r.x, r.y + r.height),
                Point::new(r.x + r.width, r.y + r.height),
            ]);
            if circle_tangents && let Obstacle::Circle { center, radius } = *obstacle {
                // 轴向和45度支撑点提供直线及倒角的相切临界值。
                let diagonal = radius * std::f32::consts::FRAC_1_SQRT_2;
                points.extend([
                    Point::new(center.x - radius, center.y),
                    Point::new(center.x + radius, center.y),
                    Point::new(center.x, center.y - radius),
                    Point::new(center.x, center.y + radius),
                    Point::new(center.x - diagonal, center.y - diagonal),
                    Point::new(center.x + diagonal, center.y - diagonal),
                    Point::new(center.x - diagonal, center.y + diagonal),
                    Point::new(center.x + diagonal, center.y + diagonal),
                ]);
            }
        }
        points.extend(self.occupied.iter().flatten().copied());
        points
    }

    fn clear(&self, points: &[Point]) -> bool {
        points.windows(2).all(|pair| {
            !self
                .obstacles
                .iter()
                .any(|obstacle| obstacle.hits(pair[0], pair[1]))
                && !self
                    .occupied
                    .iter()
                    .flat_map(|line| line.windows(2))
                    .any(|line| overlaps(pair[0], pair[1], line[0], line[1]))
        })
    }

    fn rectangular(&self, start: Point, end: Point) -> Option<Vec<Point>> {
        let mut xs = vec![start.x, end.x];
        let mut ys = vec![start.y, end.y];
        // 轴向骨架只需外接边界；圆的相切候选留给倒角，避免扩大笛卡尔网格。
        for p in self.vertices(false) {
            xs.extend([p.x - EPSILON, p.x + EPSILON]);
            ys.extend([p.y - EPSILON, p.y + EPSILON]);
        }
        let xs = coordinates(xs, start.x, end.x);
        let ys = coordinates(ys, f32::NEG_INFINITY, f32::INFINITY);
        let nx = xs.len();
        let count = nx * ys.len();
        let point = |index: usize| Point::new(xs[index % nx], ys[index / nx]);
        let index = |p: Point| {
            ys.iter().position(|&y| y == p.y).unwrap() * nx
                + xs.iter().position(|&x| x == p.x).unwrap()
        };
        let from = index(start);
        let to = index(end);
        let mut cost = vec![f32::INFINITY; count * 2];
        let mut turns = vec![usize::MAX; count * 2];
        let mut previous = vec![usize::MAX; count * 2];
        let mut queue = BinaryHeap::new();
        for direction in 0..2 {
            cost[from * 2 + direction] = 0.0;
            turns[from * 2 + direction] = 0;
            queue.push(Reverse((0_u32, 0_usize, from * 2 + direction)));
        }
        while let Some(Reverse((bits, turn_count, state))) = queue.pop() {
            let distance = f32::from_bits(bits);
            if distance > cost[state] || (distance == cost[state] && turn_count > turns[state]) {
                continue;
            }
            let current = state / 2;
            if current == to {
                let mut path = vec![point(current)];
                let mut state = state;
                while previous[state] != usize::MAX {
                    state = previous[state];
                    path.push(point(state / 2));
                }
                path.reverse();
                return Some(simplify(path));
            }
            let x = current % nx;
            let y = current / nx;
            let neighbors = [
                x.checked_sub(1).map(|_| current - 1),
                (x + 1 < nx).then_some(current + 1),
                y.checked_sub(1).map(|_| current - nx),
                (y + 1 < ys.len()).then_some(current + nx),
            ];
            for next in neighbors.into_iter().flatten() {
                let a = point(current);
                let b = point(next);
                let direction = usize::from(a.x == b.x);
                if (next == to && direction != 0) || !self.clear(&[a, b]) {
                    continue;
                }
                let next_state = next * 2 + direction;
                let distance = distance + a.distance(b);
                let turn_count = turn_count + usize::from(direction != state % 2);
                if distance < cost[next_state]
                    || (distance == cost[next_state] && turn_count < turns[next_state])
                {
                    cost[next_state] = distance;
                    turns[next_state] = turn_count;
                    previous[next_state] = state;
                    queue.push(Reverse((distance.to_bits(), turn_count, next_state)));
                }
            }
        }
        None
    }

    fn chamfer(&self, points: Vec<Point>) -> Vec<Point> {
        let vertices = self.vertices(true);
        let mut result = vec![points[0]];
        for index in 1..points.len() - 1 {
            let corner = points[index];
            let before = *result.last().unwrap();
            let after = points[index + 1];
            let incoming = corner - before;
            let outgoing = after - corner;
            let u = incoming / incoming.x.hypot(incoming.y);
            let v = outgoing / outgoing.x.hypot(outgoing.y);
            let limit = incoming.x.hypot(incoming.y).min(
                outgoing.x.hypot(outgoing.y) / if index + 2 < points.len() { 2.0 } else { 1.0 },
            );
            let normal = iced::Vector::new(u.y + v.y, -u.x - v.x);
            let dot = |a: iced::Vector, b: iced::Vector| a.x * b.x + a.y * b.y;
            let mut radii = vec![0.0, limit];
            for p in &vertices {
                radii.push(dot(corner - *p, normal) / dot(u, normal));
                for (component, delta) in [
                    (u.x, corner.x - p.x),
                    (u.y, corner.y - p.y),
                    (-v.x, corner.x - p.x),
                    (-v.y, corner.y - p.y),
                ] {
                    if component != 0.0 {
                        radii.push(delta / component);
                    }
                }
            }
            let mut chosen = vec![before, corner, after];
            let mut score = length(&chosen);
            for radius in candidates(radii, 0.0, limit) {
                let a = corner - u * radius;
                let b = corner + v * radius;
                let candidate = simplify(vec![before, a, b, after]);
                if self.clear(&candidate) && length(&candidate) < score {
                    score = length(&candidate);
                    chosen = candidate;
                }
            }
            result.extend(chosen.into_iter().skip(1).take_while(|p| *p != after));
        }
        result.push(*points.last().unwrap());
        simplify(result)
    }
}

fn candidates(values: Vec<f32>, low: f32, high: f32) -> Vec<f32> {
    coordinates(
        values
            .into_iter()
            .flat_map(|v| [v - EPSILON, v, v + EPSILON])
            .collect(),
        low,
        high,
    )
}

fn coordinates(values: Vec<f32>, low: f32, high: f32) -> Vec<f32> {
    let mut values: Vec<_> = values
        .into_iter()
        .filter(|v| v.is_finite() && *v >= low && *v <= high)
        .collect();
    values.sort_by(f32::total_cmp);
    values.dedup_by(|a, b| *a == *b);
    values
}

fn hits_rectangle(a: Point, b: Point, r: Rectangle) -> bool {
    let mut low: f32 = 0.0;
    let mut high: f32 = 1.0;
    for (origin, delta, min, max) in [
        (a.x, b.x - a.x, r.x, r.x + r.width),
        (a.y, b.y - a.y, r.y, r.y + r.height),
    ] {
        if delta == 0.0 {
            if origin <= min || origin >= max {
                return false;
            }
        } else {
            let from = (min - origin) / delta;
            let to = (max - origin) / delta;
            low = low.max(from.min(to));
            high = high.min(from.max(to));
            if low > high {
                return false;
            }
        }
    }
    low < high
}

fn overlaps(a: Point, b: Point, c: Point, d: Point) -> bool {
    let delta = b - a;
    let length = delta.x.hypot(delta.y);
    if length < 1e-5 {
        return false;
    }
    let projection = |p: Point| ((p.x - a.x) * delta.x + (p.y - a.y) * delta.y) / length;
    let distance = |p: Point| ((p.x - a.x) * delta.y - (p.y - a.y) * delta.x).abs() / length;
    distance(c) < 0.001
        && distance(d) < 0.001
        && projection(c).max(projection(d)).min(length) - projection(c).min(projection(d)).max(0.0)
            > 0.001
}

fn length(points: &[Point]) -> f32 {
    points.windows(2).map(|p| p[0].distance(p[1])).sum()
}

fn simplify(points: Vec<Point>) -> Vec<Point> {
    let mut result: Vec<Point> = Vec::with_capacity(points.len());
    for p in points {
        if result
            .last()
            .is_some_and(|previous| previous.distance(p) < 1e-5)
        {
            continue;
        }
        if result.len() >= 2 {
            let a = result[result.len() - 2];
            let b = result[result.len() - 1];
            let u = b - a;
            let v = p - b;
            if (u.x * v.y - u.y * v.x).abs() < 1e-6 * u.x.hypot(u.y) * v.x.hypot(v.y)
                && u.x * v.x + u.y * v.y >= 0.0
            {
                result.pop();
            }
        }
        result.push(p);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_angles(points: &[Point]) {
        assert!(points.len() >= 2);
        for pair in points.windows(2) {
            let delta = pair[1] - pair[0];
            assert!(
                delta.x.abs() < 0.001
                    || delta.y.abs() < 0.001
                    || (delta.x.abs() - delta.y.abs()).abs() < 0.001,
                "{points:?}"
            );
        }
    }

    #[test]
    fn maximum_chamfer_keeps_the_shortest_path_through_the_controller() {
        let start = Point::ORIGIN;
        let end = Point::new(20.0, 10.0);
        assert_eq!(
            route(start, end, Side::Right, &[], &[]),
            [start, Point::new(10.0, 10.0), end]
        );
        // 原先位于手柄内部的 (4,4) 转折不再受轮廓限制，无须增加首段绕行。
        let end = Point::new(20.0, 4.0);
        assert_eq!(
            route(start, end, Side::Right, &[], &[]),
            [start, Point::new(4.0, 4.0), end]
        );
        let end = Point::new(20.0, 0.0);
        assert_eq!(route(start, end, Side::Right, &[], &[]), [start, end]);
    }

    #[test]
    fn other_buttons_limit_the_chamfer() {
        let obstacles = [Rectangle {
            x: 4.0,
            y: 3.0,
            width: 3.0,
            height: 3.0,
        }];
        let points = route(
            Point::ORIGIN,
            Point::new(20.0, 10.0),
            Side::Right,
            &obstacles.map(Obstacle::Rectangle),
            &[],
        );
        assert_angles(&points);
        assert!(
            points
                .windows(2)
                .all(|p| !hits_rectangle(p[0], p[1], obstacles[0]))
        );
        assert_ne!(
            points,
            [
                Point::ORIGIN,
                Point::new(10.0, 10.0),
                Point::new(20.0, 10.0)
            ]
        );
    }

    #[test]
    fn shared_rows_do_not_overlap_existing_lines() {
        let occupied = vec![vec![
            Point::new(2.0, 0.0),
            Point::new(8.0, 6.0),
            Point::new(20.0, 6.0),
        ]];
        let points = route(
            Point::ORIGIN,
            Point::new(20.0, 10.0),
            Side::Right,
            &[],
            &occupied,
        );
        assert_angles(&points);
        assert!(
            Scene {
                obstacles: &[],
                occupied: &occupied
            }
            .clear(&points)
        );
    }

    #[test]
    fn crossing_and_nearby_lines_do_not_force_a_longer_route() {
        let start = Point::ORIGIN;
        let end = Point::new(20.0, 10.0);
        for occupied in [
            vec![Point::new(5.0, 0.0), Point::new(5.0, 10.0)],
            vec![Point::new(1.0, 1.01), Point::new(9.0, 9.01)],
        ] {
            assert_eq!(
                route(start, end, Side::Right, &[], &[occupied]),
                [start, Point::new(10.0, 10.0), end]
            );
        }
    }

    #[test]
    fn vertical_departure_follows_the_target_and_keeps_a_horizontal_tail() {
        for (start, end, departure, bend) in [
            (
                Point::ORIGIN,
                Point::new(100.0, 200.0),
                Point::new(0.0, 124.0),
                Point::new(76.0, 200.0),
            ),
            (
                Point::new(0.0, 200.0),
                Point::new(100.0, 0.0),
                Point::new(0.0, 76.0),
                Point::new(76.0, 0.0),
            ),
        ] {
            let points = route(start, end, Side::Right, &[], &[]);
            assert_eq!(points, [start, departure, bend, end]);
            assert_eq!(bend.distance(end), 24.0);
            assert_angles(&points);
        }
    }

    #[test]
    fn horizontal_departure_is_only_used_when_the_vertical_template_is_blocked() {
        let start = Point::ORIGIN;
        let end = Point::new(100.0, 50.0);
        let diagonal_obstacle = Rectangle {
            x: 20.0,
            y: 15.0,
            width: 10.0,
            height: 10.0,
        };
        // H-D-H 可以更短，但可行 V-D-H 必须优先，并取其最大的可行倒角。
        let points = route(
            start,
            end,
            Side::Right,
            &[Obstacle::Rectangle(diagonal_obstacle)],
            &[],
        );
        assert_eq!(
            points,
            [start, Point::new(0.0, 5.0), Point::new(45.0, 50.0), end]
        );
        let vertical_obstacle = Rectangle {
            x: -1.0,
            y: 1.0,
            width: 2.0,
            height: 49.0,
        };
        let obstacles = [diagonal_obstacle, vertical_obstacle];
        let points = route(
            start,
            end,
            Side::Right,
            &obstacles.map(Obstacle::Rectangle),
            &[],
        );
        assert_eq!(
            points,
            [start, Point::new(15.0, 0.0), Point::new(65.0, 50.0), end]
        );
        assert!(points[points.len() - 2].distance(end) >= 24.0);
        assert!(
            Scene {
                obstacles: &obstacles.map(Obstacle::Rectangle),
                occupied: &[]
            }
            .clear(&points)
        );
        assert_angles(&points);
    }

    #[test]
    fn round_buttons_keep_vertical_departure_through_clear_corners() {
        // Xbox X 下行后斜出：避开 A 和右摇杆的圆形轮廓，允许通过外接矩形的空白角。
        let obstacles = [
            Obstacle::Circle {
                center: Point::new(48.0, 48.0),
                radius: 26.25,
            },
            Obstacle::Circle {
                center: Point::new(-42.987, 107.095),
                radius: 52.796,
            },
        ];
        let points = route(
            Point::ORIGIN,
            Point::new(320.0, 230.0),
            Side::Right,
            &obstacles,
            &[],
        );
        assert_angles(&points);
        assert_eq!(points.len(), 4);
        assert_eq!(points[1].x, 0.0);
        assert!(points[1].y > 0.0);
        assert!(
            Scene {
                obstacles: &obstacles,
                occupied: &[]
            }
            .clear(&points)
        );
        assert!(points.windows(2).any(|pair| hits_rectangle(
            pair[0],
            pair[1],
            obstacles[0].bounds()
        )));
    }

    #[test]
    fn mirrored_and_rotated_routes_keep_the_same_geometry() {
        let obstacle = Rectangle {
            x: 4.0,
            y: 3.0,
            width: 3.0,
            height: 3.0,
        };
        let start = Point::ORIGIN;
        let end = Point::new(20.0, 10.0);
        let original = route(
            start,
            end,
            Side::Right,
            &[Obstacle::Rectangle(obstacle)],
            &[],
        );
        for side in [Side::Left, Side::Top, Side::Bottom] {
            let a = side.world(obstacle.position());
            let b = side.world(Point::new(
                obstacle.x + obstacle.width,
                obstacle.y + obstacle.height,
            ));
            let obstacle = Rectangle {
                x: a.x.min(b.x),
                y: a.y.min(b.y),
                width: (a.x - b.x).abs(),
                height: (a.y - b.y).abs(),
            };
            let actual = route(
                side.world(start),
                side.world(end),
                side,
                &[Obstacle::Rectangle(obstacle)],
                &[],
            );
            let expected: Vec<_> = original.iter().map(|&p| side.world(p)).collect();
            assert_eq!(actual, expected);
            assert_angles(&actual);
        }
    }
}
