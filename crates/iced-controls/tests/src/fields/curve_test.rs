use super::*;
use crate::style::Dimensions;

#[test]
fn larger_markers_stay_inside_the_curve_and_remain_clickable() {
    let plot = Plot {
        palette: Style {
            dimensions: Dimensions {
                curve_marker_size: 20.0,
                ..Dimensions::default()
            },
            ..Style::default()
        },
        points: vec![],
        markers: vec![(1, [0.0, 1.0]), (2, [1.0, 0.0])],
        digital: vec![],
        boundaries: [0.0, 1.0],
        on_drag: None::<fn(usize, MarkerEdit)>,
    };
    let bounds = Rectangle::new(Point::new(30.0, 40.0), Size::new(100.0, 100.0));
    let area = plot_area(bounds, plot.palette.dimensions.curve_marker_size);
    assert_eq!(
        area,
        Rectangle::new(Point::new(40.0, 50.0), Size::new(80.0, 80.0))
    );
    assert_eq!(project(area, [1.0, 0.0]), Point::new(120.0, 130.0));
    assert_eq!(
        plot.marker_at(area, Point::new(31.0, 50.0)),
        Some((1, Point::new(40.0, 50.0)))
    );
    assert_eq!(plot.marker_at(area, Point::new(29.0, 50.0)), None);
}
