//! 公共引线路由和绘制。直角骨架最大化 45° 倒角，按钮为硬障碍，已有连线参与避让。

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::ops::Range;
use std::sync::Arc;

use iced::Color;
use iced::Length;
use iced::Theme;
use iced::Transformation;
use iced::advanced::Layout;
use iced::advanced::Renderer as _;
use iced::advanced::Widget;
use iced::advanced::layout;
use iced::advanced::renderer;
use iced::advanced::widget::Tree;
use iced::advanced::widget::tree;
use iced::mouse;

use crate::Element;
use crate::layout::Point;
use crate::layout::Rectangle;
use crate::layout::Size;
use crate::layout::Vector;
use crate::render::Renderer;
use crate::render::color;
use crate::render::geometry;
use crate::render::geometry::Renderer as _;
use crate::render::mesh;
use crate::render::mesh::Renderer as _;
use crate::render::strip_outline;

#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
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

    pub(super) fn world(self, point: Point) -> Point {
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
pub enum Obstacle {
    Rectangle(Rectangle),
    Circle {
        center: Point,
        radius: f32,
    },
    /// 四点的凸包，输入顺序不限。
    ConvexHull([Point; 4]),
}

impl Obstacle {
    pub fn bounds(self) -> Rectangle {
        match self {
            Self::Rectangle(bounds) => bounds,
            Self::Circle { center, radius } => Rectangle {
                x: center.x - radius,
                y: center.y - radius,
                width: 2.0 * radius,
                height: 2.0 * radius,
            },
            Self::ConvexHull([first, rest @ ..]) => rest
                .into_iter()
                .fold(Rectangle::new(first, Size::ZERO), |bounds, point| {
                    bounds.union(&Rectangle::new(point, Size::ZERO))
                }),
        }
    }

    pub fn hits(self, a: Point, b: Point) -> bool {
        match self {
            Self::Rectangle(bounds) => hits_rectangle(a, b, bounds),
            Self::ConvexHull(points) => hits_hull(a, b, &points),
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
/// 此模板无解时尝试其他单斜线路径，再使用直角骨架避障。
/// 按钮不可穿越、共线不可重合，交叉允许。
/// 通道受阻时返回空路径。
pub fn route(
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
        .map(|&obstacle| match obstacle {
            Obstacle::ConvexHull(points) => Obstacle::ConvexHull(points.map(|p| side.local(p))),
            Obstacle::Circle { center, radius } => Obstacle::Circle {
                center: side.local(center),
                radius,
            },
            Obstacle::Rectangle(rect) => {
                let a = side.local(rect.position());
                let b = side.local(Point::new(rect.x + rect.width, rect.y + rect.height));
                Obstacle::Rectangle(Rectangle {
                    x: a.x.min(b.x),
                    y: a.y.min(b.y),
                    width: (a.x - b.x).abs(),
                    height: (a.y - b.y).abs(),
                })
            }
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
    if dy == 0.0 && scene.clear(&[start, end]) {
        return vec![side.world(start), side.world(end)];
    }
    // 最大倒角可行时无需收集、排序其它候选；它已经是此模板的最短路径。
    let limit = dy.abs().min(span - tail);
    let chamfer = |radius| {
        simplify(vec![
            start,
            Point::new(start.x, end.y - direction * radius),
            Point::new(start.x + radius, end.y),
            end,
        ])
    };
    let direct = chamfer(limit);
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
        let points = chamfer(radius);
        if scene.clear(&points) {
            return points.into_iter().map(|point| side.world(point)).collect();
        }
    }
    let diagonal = dy.abs();
    // 从起点附近开始尝试斜线，空间不足时缩短尾段，仍保留一半长度供缩放时对齐按钮。
    let departure_limit = span - diagonal - tail / 2.0;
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
    // 允许以 45° 接入，省去为了垂直入线而产生的绕行。
    let approach = [start, Point::new(end.x - diagonal, start.y), end];
    if diagonal > EPSILON && approach[1].x > start.x + EPSILON && scene.clear(&approach) {
        return approach
            .into_iter()
            .map(|point| side.world(point))
            .collect();
    }
    // 简单路径确实无解时才增加直角避让段；交叉不构成绕路理由。
    if scene.clear(&[tail_start, end])
        && let Some(points) = scene.rectangular(start, tail_start)
    {
        let mut points = scene.chamfer(points);
        points.push(end);
        let points = simplify(points);
        if scene.clear(&points) {
            return points.into_iter().map(|point| side.world(point)).collect();
        }
    }
    Vec::new()
}

/// 按钮横移时重接末段，点状起点先向外出线。有余量时接到边缘中央，否则沿直边调整斜线落点。
pub fn attach(
    points: &mut Vec<Point>,
    end: Point,
    side: Side,
    edge_length: f32,
    pitch_changed: bool,
    point_source: bool,
) {
    let [.., from, last] = *points.as_slice() else {
        return;
    };
    let end = side.local(end);
    let mut bend = side.local(from);
    let mut tip = side.local(last);
    // 等比投影保留已避障的斜向出线，只需移动水平尾段的终点。
    if !pitch_changed
        && point_source
        && let [start, _, last] = points.as_mut_slice()
        && start.x != from.x
        && start.y != from.y
        && (tip.y - bend.y).abs() < 0.001
        && end.x > bend.x
    {
        *last = side.world(end);
        return;
    }
    // 按钮间距与底图缩放比例不同时，保留连续斜线共用的起点。
    if pitch_changed || (point_source && points.len() > 2) {
        let straight = (tip.y - bend.y).abs() < 0.001;
        let direct = straight && points.len() == 2;
        // 回溯连续的 45° 段，横向直段可以吸收按钮的位移。
        let mut index = points.len().saturating_sub(if straight { 3 } else { 2 });
        bend = side.local(points[index]);
        while index > 0 {
            let previous = side.local(points[index - 1]);
            if (bend.y - previous.y).abs() <= 0.001 {
                break;
            }
            if (bend.x - previous.x).abs() < 0.001 {
                bend.y += end.y - tip.y;
                break;
            }
            bend = previous;
            index -= 1;
        }
        points.truncate(index);
        let delta = end - bend;
        let mut room = delta.x - delta.y.abs();
        // 直线和点状起点保留向外的出线空间，避免斜线切入轮廓。
        if (direct || point_source) && room > 0.0 {
            if index == 0 && delta.y.abs() > 0.001 {
                points.push(side.world(bend));
                room *= 0.5;
                bend.x += room;
            } else if let [start] = points.as_slice()
                && (bend.x - side.local(*start).x).abs() < 0.001
            {
                let start = side.local(*start);
                let step = bend.y - start.y;
                let lift = room.min(step.abs()) * 0.5;
                points.push(side.world(start + Vector::new(lift, step.signum() * lift)));
                bend.x += lift;
                room -= lift;
            }
        }
        points.push(side.world(bend));
        tip = Point::new(end.x - room, end.y);
    } else {
        points.pop();
    }
    let tail = tip - bend;
    if tail.y.abs() < 0.001 || (tail.x - tail.y.abs()).abs() > 0.001 {
        points.push(side.world(end));
        return;
    }
    // 放大后，斜线先到达按钮的中心线，再向外直达边缘。
    if end.x - tip.x > EPSILON {
        points.push(side.world(Point::new(tip.x, end.y)));
        points.push(side.world(end));
        return;
    }
    let before = points.len().saturating_sub(2);
    let start = side.local(points[before]);
    // 只在边的中央一半内滑动。余下的位移沿原来的直段吸收。
    let inset = edge_length / 4.0;
    let minimum = (tail.y.abs() - inset).max(EPSILON);
    let diagonal = (end.x - bend.x)
        .clamp(minimum, tail.y.abs() + inset)
        .min(end.x - start.x);
    if diagonal < minimum {
        points.clear();
        return;
    }
    let join = Point::new((end.x - diagonal).max(start.x), bend.y);
    let entry = Point::new(end.x, bend.y + tail.y.signum() * (end.x - join.x));
    points.truncate(before + 1);
    if join.x > start.x {
        points.push(side.world(join));
    }
    points.push(side.world(entry));
}

/// 延长避障后的第一段 45° 斜线，有余量时垂直接到边缘中央。
pub fn shorten_approach(
    route: &[Point],
    end: Point,
    side: Side,
    edge_length: f32,
    obstacles: &[Obstacle],
    occupied: &[&[Point]],
) -> Option<Vec<Point>> {
    let [start, bend, next, ..] = *route else {
        return None;
    };
    let incoming = side.local(bend) - side.local(start);
    let slope = side.local(next) - side.local(bend);
    let end = side.local(end);
    let departure = side.local(bend);
    let remaining = end - departure;
    let diagonal = remaining.x.min(remaining.y.abs());
    if incoming.x <= EPSILON
        || incoming.y.abs() > 0.001
        || slope.x <= EPSILON
        || (slope.x - slope.y.abs()).abs() > 0.001
        || slope.y.signum() != remaining.y.signum()
        || diagonal <= EPSILON
        || remaining.y.abs() - diagonal > edge_length / 4.0
    {
        return None;
    }
    let corner = departure + Vector::new(diagonal, slope.y.signum() * diagonal);
    let mut points = vec![start, bend, side.world(corner)];
    if end.x > corner.x {
        points.push(side.world(end));
    }
    Scene {
        obstacles,
        occupied,
    }
    .clear(&points)
    .then_some(points)
}

struct Scene<'a, Path> {
    obstacles: &'a [Obstacle],
    occupied: &'a [Path],
}

impl<Path: AsRef<[Point]>> Scene<'_, Path> {
    fn vertices(&self, circle_tangents: bool) -> Vec<Point> {
        let mut points = Vec::new();
        for obstacle in self.obstacles {
            if let Obstacle::ConvexHull(vertices) = *obstacle {
                points.extend(vertices);
                continue;
            }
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
        points.extend(
            self.occupied
                .iter()
                .flat_map(|path| path.as_ref().iter().copied()),
        );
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
                    .flat_map(|line| line.as_ref().windows(2))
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
            let row = ys.iter().position(|&y| y == p.y)?;
            let column = xs.iter().position(|&x| x == p.x)?;
            Some(row * nx + column)
        };
        let from = index(start)?;
        let to = index(end)?;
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

    #[expect(clippy::expect_used, reason = "原路径含首尾且倒角结果以起点初始化")]
    fn chamfer(&self, points: Vec<Point>) -> Vec<Point> {
        let vertices = self.vertices(true);
        let mut result = vec![points[0]];
        for index in 1..points.len() - 1 {
            let corner = points[index];
            let before = *result.last().expect("倒角路径已写入起点");
            let after = points[index + 1];
            let incoming = corner - before;
            let outgoing = after - corner;
            let u = incoming / incoming.x.hypot(incoming.y);
            let v = outgoing / outgoing.x.hypot(outgoing.y);
            let limit = incoming.x.hypot(incoming.y).min(
                outgoing.x.hypot(outgoing.y) / if index + 2 < points.len() { 2.0 } else { 1.0 },
            );
            let normal = Vector::new(u.y + v.y, -u.x - v.x);
            let dot = |a: Vector, b: Vector| a.x * b.x + a.y * b.y;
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
        result.push(*points.last().expect("待倒角的引线路径必须有终点"));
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

/// 分离轴检测。凸包的边必在四点的六条连线中，无需排序或约定绕向。
/// 与矩形和圆形障碍一致，允许沿边经过或只触及顶点。
fn hits_hull(a: Point, b: Point, points: &[Point; 4]) -> bool {
    let separated = |from: Point, to: Point| {
        let edge = to - from;
        let project = |p: Point| edge.x * (p.y - from.y) - edge.y * (p.x - from.x);
        let (u, v) = (project(a), project(b));
        from != to
            && (points.iter().all(|&p| project(p) <= u.min(v))
                || points.iter().all(|&p| project(p) >= u.max(v)))
    };
    !separated(a, b)
        && !points
            .iter()
            .enumerate()
            .any(|(i, &p)| points[i + 1..].iter().any(|&q| separated(p, q)))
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

/// 引线绘制和障碍物避让使用同一半线宽。
pub const HALF_WIDTH: f32 = 0.5;

/// 第一段可在起点处指定两个端点，让线头贴合圆弧。
pub struct Line<'a> {
    pub route: &'a [Point],
    pub cap: Option<[Point; 2]>,
    pub tint: Color,
}

#[derive(Clone)]
pub struct Layer {
    size: Size,
    mesh: mesh::Cache,
    strips: Arc<[(Range<usize>, Color)]>,
}

impl Layer {
    /// 按传入顺序绘制，将同层的路径合成一个可缓存网格。
    pub fn new(size: Size, lines: &[Line<'_>]) -> Self {
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        let mut strips = Vec::with_capacity(lines.len());
        for &Line { route, cap, tint } in lines {
            if route.len() < 2 {
                continue;
            }
            let first = cap.map_or(route[0], |[a, b]| a + (b - a) * 0.5);
            let base = vertices.len();
            let normal = |a: Point, b: Point| {
                let delta = b - a;
                Vector::new(-delta.y, delta.x) / delta.x.hypot(delta.y)
            };
            let mut before = first;
            for (index, point) in std::iter::once(first)
                .chain(route[1..].iter().copied())
                .enumerate()
            {
                let offset = if index == 0 {
                    normal(point, route[1])
                } else if index + 1 == route.len() {
                    normal(before, point)
                } else {
                    let a = normal(before, point);
                    let b = normal(point, route[index + 1]);
                    (a + b) / (1.0 + a.x * b.x + a.y * b.y)
                };
                // 斜线的平端向按钮底下延长半个线宽，避免边缘露出三角形缝隙。
                let point = if index + 1 == route.len() && offset.x != 0.0 && offset.y != 0.0 {
                    point + Vector::new(offset.y, -offset.x) * HALF_WIDTH
                } else {
                    point
                };
                // 实际线宽由网格定义，边缘覆盖率交给窗口的 MSAA。
                let ends = match cap {
                    Some(ends) if index == 0 => ends,
                    _ => [HALF_WIDTH, -HALF_WIDTH].map(|distance| point + offset * distance),
                };
                for position in ends {
                    vertices.push(mesh::SolidVertex2D {
                        position: [position.x, position.y],
                        color: color::pack(tint),
                    });
                }
                if index > 0 {
                    let next = (base + index * 2) as u32;
                    indices.extend([next - 2, next - 1, next, next, next - 1, next + 1]);
                }
                before = point;
            }
            strips.push((base..vertices.len(), tint));
        }
        let buffers = mesh::Indexed { vertices, indices };
        // 无可行引线时不生成空网格，GPU 上传要求顶点和索引缓冲非空。
        let mesh = if buffers.indices.is_empty() {
            mesh::Cache::new(Arc::from([]))
        } else {
            mesh::Cache::new(Arc::from([mesh::Mesh::Solid {
                buffers,
                transformation: Transformation::IDENTITY,
                clip_bounds: Rectangle::with_size(size),
            }]))
        };
        Self {
            size,
            mesh,
            strips: strips.into(),
        }
    }

    pub fn view<'a, Message: 'a>(self) -> Element<'a, Message> {
        Element::new(self)
    }

    #[cfg(feature = "test-support")]
    pub fn mesh(&self) -> &mesh::Cache {
        &self.mesh
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Layer {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<geometry::Cache<Renderer>>()
    }

    fn state(&self) -> tree::State {
        tree::State::new((self.mesh.id(), geometry::Cache::<Renderer>::new()))
    }

    fn diff(&self, tree: &mut Tree) {
        let (id, cache) = tree
            .state
            .downcast_mut::<(mesh::Id, geometry::Cache<Renderer>)>();
        if *id != self.mesh.id() {
            *id = self.mesh.id();
            cache.clear();
        }
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.size.width.into(), self.size.height.into())
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, _: &layout::Limits) -> layout::Node {
        layout::Node::new(self.size)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
        renderer.with_translation(layout.position() - Point::ORIGIN, |renderer| {
            if renderer.is_software() {
                let [mesh::Mesh::Solid { buffers, .. }] = self.mesh.batch() else {
                    return;
                };
                // 复用同一批引线，避免软件渲染器把静止的线条也算进每帧的重绘区域。
                let (_, cache) = tree
                    .state
                    .downcast_ref::<(mesh::Id, geometry::Cache<Renderer>)>();
                let geometry = cache.draw(renderer, self.size, |frame| {
                    for (range, tint) in self.strips.iter() {
                        frame.fill(&strip_outline(&buffers.vertices[range.clone()]), *tint);
                    }
                });
                renderer.draw_geometry(geometry);
            } else {
                renderer.draw_mesh_cache(self.mesh.clone());
            }
        });
    }
}

#[cfg(test)]
#[path = "../../../tests/src/graphics/diagram/leader_test.rs"]
mod tests;
