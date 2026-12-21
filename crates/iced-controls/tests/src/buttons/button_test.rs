use super::*;
use crate::style::Dimensions;
use crate::style::Radius;

#[test]
fn outlined_and_icon_buttons_share_highlight_colors() {
    let radius = Radius::new(6.0).top_right(2.0);
    let palette = ControlStyle {
        radius,
        dimensions: Dimensions {
            outline_width: 2.5,
            ..Dimensions::default()
        },
        ..ControlStyle::default()
    };
    for status in [Status::Active, Status::Disabled] {
        let outlined = style(palette, Tone::Outline, status);
        assert_eq!(outlined.border.width, 2.5);
        assert_eq!(outlined.border.color, palette.control_outline);
        assert_eq!(outlined.text_color, palette.secondary);
        let icon = style(palette, Tone::Text, status);
        assert_eq!(icon.border.width, 0.0);
        assert_eq!(icon.text_color, palette.secondary);
        assert_eq!(icon.background, None);
    }
    for status in [Status::Hovered, Status::Pressed] {
        let dropdown = outlined_style(palette, false, status);
        assert_eq!(dropdown.border.width, 2.5);
        assert_eq!(dropdown.border.color, palette.control_outline);
        assert_eq!(dropdown.background, Some(palette.control.into()));
        assert_eq!(dropdown, outlined_style(palette, true, Status::Active));
        for tone in [Tone::Text, Tone::Outline, Tone::Danger] {
            let button = style(palette, tone, status);
            let color = if matches!(tone, Tone::Danger) {
                palette.danger
            } else {
                palette.control
            };
            assert_eq!(button.background, Some(color.into()));
            assert_eq!(button.border.width, 0.0);
            assert_eq!(button.border.radius, radius);
            assert_eq!(button.text_color, palette.text_bright);
        }
    }
}
