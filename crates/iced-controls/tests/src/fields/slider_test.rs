use iced::Point;
use iced::Size;

use super::*;
use crate::layout::space;
use crate::style::Dimensions;
use crate::tests::View;
use crate::tests::headless_renderer;

#[test]
#[ignore = "需要 GPU 的滑块布局回归"]
fn edited_and_read_only_sliders_honor_the_instance_dimensions() {
    let renderer = headless_renderer();
    let style = Style {
        dimensions: Dimensions {
            slider_height: 26.0,
            slider_spacing: 9.0,
            number_input_min_width: 44.0,
            number_input_padding: [0, 6].into(),
            ..Dimensions::default()
        },
        ..Style::default()
    };
    let change = std::convert::identity::<f32>;
    let mut previous = None;
    for (range, value, on_change, editable) in [
        (0.0..=100.0, 5.0, Some(change), true),
        (0.0..=100.0, 62.5, Some(change), true),
        (0.0..=100.0, 99.99, Some(change), true),
        (0.0..=100.0, 100.0, None, false),
        (5.0..=5.0, 5.0, Some(change), false),
    ] {
        let slider = view(
            style,
            space().height(20),
            range,
            value,
            0.01,
            Display {
                text: format!("{value}%"),
                width_sample: "99.99%".into(),
            },
            on_change,
        );
        let view = View::new(slider, &renderer, Size::new(320.0, 240.0), Point::ORIGIN);
        let column = &view.node.children()[0];
        let header = &column.children()[0];
        let track = column.children()[1].bounds();
        assert_eq!(track.height, 26.0);
        let track_node = &column.children()[1];
        let rail = if editable {
            &track_node.children()[0]
        } else {
            track_node
        };
        let bar = rail.children()[0].bounds();
        assert_eq!(bar.y + bar.height, track.height);
        assert_eq!(track.y - header.bounds().height, 9.0);
        let value_width = view.node.children()[1].bounds().width;
        assert!(value_width > style.dimensions.number_input_min_width);
        let widths = (track.width, value_width);
        assert_eq!(previous.get_or_insert(widths), &widths);
    }
}
