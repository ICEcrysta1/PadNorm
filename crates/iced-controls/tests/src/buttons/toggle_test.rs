use iced::Size;

use super::*;
use crate::layout::Length;
use crate::style::Dimensions;

#[test]
fn track_dimensions_can_be_overridden_for_one_instance() {
    let custom = Style {
        dimensions: Dimensions {
            toggle_track_size: Size::new(54.0, 26.0),
            ..Dimensions::default()
        },
        ..Style::default()
    };
    for selected in [true, false] {
        let enabled = view(custom, selected, Some(()));
        let disabled = view(custom, selected, None::<()>);
        let size = Size::new(Length::Fixed(54.0), Length::Fixed(26.0));
        assert_eq!(enabled.as_widget().size(), size);
        assert_eq!(disabled.as_widget().size(), size);
    }
    let defaults = view(Style::default(), false, Some(()));
    assert_eq!(
        defaults.as_widget().size(),
        Size::new(Length::Fixed(30.0), Length::Fixed(18.0))
    );
}
