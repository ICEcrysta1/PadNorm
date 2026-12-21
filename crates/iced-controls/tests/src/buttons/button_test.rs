use super::*;
use crate::style::Color;
use crate::style::Dimensions;
use crate::style::Radius;

#[test]
fn button_roles_distinguish_hover_selection_and_disabled_colors() {
    let palette = ControlStyle {
        radius: Radius::new(6.0).top_right(2.0),
        foreground: Color::WHITE,
        foreground_secondary: Color::BLACK,
        dimensions: Dimensions {
            outline_width: 2.5,
            ..Dimensions::default()
        },
        ..ControlStyle::default()
    };
    for (selected, fill) in [(false, palette.control_hover), (true, palette.control)] {
        let parent = navigation_style(palette, Status::Child { selected });
        assert_eq!(parent.background, Some(fill.into()));
        assert_eq!(parent.text_color, palette.foreground_secondary);
    }
    for status in [
        Status::Idle,
        Status::Disabled,
        Status::Hovered,
        Status::Pressed,
        Status::Selected,
    ] {
        let highlighted = matches!(status, Status::Hovered | Status::Pressed | Status::Selected);
        let fg = if highlighted {
            palette.foreground
        } else {
            palette.foreground_secondary
        };
        let background = match status {
            Status::Selected => Some(palette.control.into()),
            Status::Pressed | Status::Hovered => Some(palette.control_hover.into()),
            _ => None,
        };
        let nav = navigation_style(palette, status);
        assert_eq!((nav.background, nav.text_color), (background, fg));
        let outlined = style(palette, Tone::Outline, status);
        assert_eq!((outlined.background, outlined.text_color), (background, fg));
        assert_eq!(outlined.border.radius, palette.radius);
        if status == Status::Selected {
            assert_eq!(outlined.border.width, 0.0);
        } else {
            assert_eq!(outlined.border.width, 2.5);
            assert_eq!(outlined.border.color, palette.outline_secondary);
        }
        let icon = style(palette, Tone::Icon, status);
        assert_eq!(
            icon.background,
            highlighted.then_some(palette.control.into())
        );
        assert_eq!(icon.text_color, fg);
        let danger = style(palette, Tone::Danger, status);
        assert_eq!(danger.background, None);
        assert_eq!(danger.border.width, 2.5);
        assert_eq!(danger.text_color, fg);
        assert_eq!(
            danger.border.color,
            if highlighted {
                palette.danger
            } else {
                palette.danger_inactive
            }
        );
        let success = style(palette, Tone::Success, status);
        let (fill, text) = if status == Status::Disabled {
            (palette.success_inactive, palette.foreground_secondary)
        } else {
            (palette.success, palette.foreground)
        };
        assert_eq!(
            (success.background, success.text_color),
            (Some(fill.into()), text)
        );
    }
}
