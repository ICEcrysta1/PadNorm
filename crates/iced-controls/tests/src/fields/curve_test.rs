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

#[test]
fn software_renderer_draws_the_curve_in_its_widget_bounds() {
    use iced::advanced::renderer::Headless;

    let palette = Style {
        curve: Color::WHITE,
        dimensions: crate::style::Dimensions {
            curve_line_width: 2.0,
            ..Default::default()
        },
        ..Style::default()
    };
    let plot = Plot {
        palette,
        points: vec![[0.2, 0.5], [0.8, 0.5]],
        markers: vec![],
        digital: vec![],
        boundaries: [0.0, 1.0],
        on_drag: None::<fn(usize, MarkerEdit)>,
    };
    let runtime = iced::executor::Default::new().unwrap();
    let mut renderer = runtime
        .block_on(<Renderer as Headless>::new(
            palette.font,
            palette.text_size.into(),
            Some("tiny-skia"),
        ))
        .unwrap();
    assert!(matches!(renderer, Renderer::Secondary(_)));
    let node = layout::Node::new(Size::new(80.0, 80.0)).move_to(Point::new(12.0, 16.0));
    let viewport = Rectangle::with_size(Size::new(110.0, 110.0));
    renderer.reset(viewport);
    plot.draw(
        &Tree::new(&plot as &dyn Widget<(), Theme, Renderer>),
        &mut renderer,
        &Theme::Dark,
        &renderer::Style::default(),
        Layout::new(&node),
        mouse::Cursor::Unavailable,
        &viewport,
    );
    let pixels = Headless::screenshot(&mut renderer, Size::new(110, 110), 1.0, Color::BLACK);
    assert_eq!(&pixels[(56 * 110 + 52) * 4..][..4], &[255, 255, 255, 255]);
}
