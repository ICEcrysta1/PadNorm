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
fn unordered_hull_blocks_the_center_but_leaves_corners_open() {
    // 不对称的四点按对角顺序传入，不能按输入顺序直接连成多边形。
    let points = [
        Point::new(0.0, 4.0),
        Point::new(10.0, 6.0),
        Point::new(4.0, 0.0),
        Point::new(6.0, 12.0),
    ];
    let hull = Obstacle::ConvexHull(points);
    assert!(hull.hits(Point::new(-2.0, 5.0), Point::new(12.0, 5.0)));
    assert!(hull.hits(Point::new(4.0, 4.0), Point::new(5.0, 5.0)));
    assert!(!hull.hits(points[0], points[2]));
    assert!(!hull.hits(Point::new(8.0, 1.0), Point::new(10.0, 3.0)));
    for side in [Side::Right, Side::Left, Side::Top, Side::Bottom] {
        let obstacle = Obstacle::ConvexHull(points.map(|p| side.world(p)));
        let start = side.world(Point::new(-2.0, 1.0));
        let end = side.world(Point::new(2.0, 1.0));
        assert!(hits_rectangle(start, end, obstacle.bounds()));
        assert_eq!(route(start, end, side, &[obstacle], &[]), [start, end]);
        // 终点前为水平接入段保留通道，验证绕行与四个方向的坐标变换。
        let end = side.world(Point::new(40.0, 5.0));
        assert!(obstacle.hits(start, end));
        let path = route(start, end, side, &[obstacle], &[]);
        assert_angles(&path);
        assert!(path.windows(2).all(|p| !obstacle.hits(p[0], p[1])));
    }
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
        Scene::<Vec<Point>> {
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
        Scene::<Vec<Point>> {
            obstacles: &obstacles,
            occupied: &[]
        }
        .clear(&points)
    );
    assert!(
        points
            .windows(2)
            .any(|pair| hits_rectangle(pair[0], pair[1], obstacles[0].bounds()))
    );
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
