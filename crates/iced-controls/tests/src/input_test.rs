use super::*;
use crate::style::Dimensions;
use crate::style::Radius;

#[test]
fn focus_and_hover_styles_preserve_the_instance_border() {
    let radius = Radius::new(9.0).bottom_left(3.0);
    let palette = ControlStyle {
        input_radius: radius,
        dimensions: Dimensions {
            outline_width: 2.0,
            ..Dimensions::default()
        },
        ..ControlStyle::default()
    };
    let theme = iced::Theme::Dark;

    let hovered = style(palette, &theme, Status::Hovered);
    let focused = style(palette, &theme, Status::Focused { is_hovered: true });
    let disabled = style(palette, &theme, Status::Disabled);
    assert_eq!(hovered.border.color, palette.outline);
    assert_eq!(focused.border.color, palette.blue);
    assert_eq!(disabled.border.color, palette.control_outline);
    assert_eq!(disabled.value, palette.text);
    for state in [hovered, focused, disabled] {
        assert_eq!(state.border.width, 2.0);
        assert_eq!(state.border.radius, radius);
    }
}
