use std::cell::Cell;

use super::*;
use crate::style::Dimensions;
use crate::style::Radius;
use crate::tests::IconProbe;

#[test]
fn configured_border_applies_to_outlined_buttons() {
    let radius = Radius::new(6.0).top_right(2.0);
    let palette = ControlStyle {
        button_radius: radius,
        dimensions: Dimensions {
            outline_width: 2.5,
            ..Dimensions::default()
        },
        ..ControlStyle::default()
    };

    let active = style(palette, Tone::Standard, Status::Active);
    assert_eq!(active.border.width, 2.5);
    assert_eq!(active.border.radius, radius);
    let disabled = style(palette, Tone::Standard, Status::Disabled);
    assert_eq!(disabled.border.width, active.border.width);
    assert_eq!(disabled.border.radius, radius);
    assert_eq!(disabled.border.color, active.border.color.scale_alpha(0.5));
    assert_eq!(style(palette, Tone::Text, Status::Active).border.width, 0.0);
}

#[test]
fn mapping_icon_uses_instance_size_and_disabled_opacity() {
    let drawn = Cell::new(None);
    let palette = ControlStyle {
        dimensions: Dimensions {
            mapping_icon_size: 23,
            ..Dimensions::default()
        },
        ..ControlStyle::default()
    };
    let _control = mapping(palette, IconProbe(&drawn), false, false, None::<()>);
    assert_eq!(drawn.get(), Some((23, 0.4)));
    let _control = mapping(
        ControlStyle::default(),
        IconProbe(&drawn),
        false,
        false,
        Some(()),
    );
    assert_eq!(drawn.get(), Some((32, 1.0)));
}
