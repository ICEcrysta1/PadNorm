//! 图文按钮、页签和下拉框的描边与选中态。

use super::button;
use super::navigation;
use crate::style::Style;

pub(crate) fn outlined_style(
    palette: Style,
    selected: bool,
    status: button::Status,
) -> button::Style {
    let mut style = navigation::style(palette, selected, status);
    style.border.color = palette.control_outline;
    style.border.width = palette.dimensions.outline_width;
    style
}

pub(crate) fn selectable_style(
    palette: Style,
    selected: bool,
    status: button::Status,
) -> button::Style {
    let mut style = outlined_style(palette, selected, status);
    if style.background.is_some() {
        style.border.width = 0.0;
    }
    style
}
