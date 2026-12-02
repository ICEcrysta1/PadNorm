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
            number_input_min_chars: 9,
            number_input_glyph_width_ratio: 1.0,
            number_input_padding: [0, 6].into(),
            ..Dimensions::default()
        },
        ..Style::default()
    };
    for editable in [true, false] {
        let on_change = editable.then_some(std::convert::identity::<f32>);
        let slider = view(
            style,
            space().height(20),
            0.0..=10.0,
            5.0,
            1.0,
            "5".into(),
            on_change,
        );
        let view = View::new(slider, &renderer, Size::new(320.0, 240.0), Point::ORIGIN);
        let header = &view.node.children()[0];
        let track = view.node.children()[1].bounds();
        assert_eq!(track.height, 26.0);
        assert_eq!(track.y - header.bounds().height, 9.0);
        if editable {
            assert_eq!(
                header.children()[1].bounds().width,
                9.0 * style.text_size + 12.0
            );
        }
    }
}
