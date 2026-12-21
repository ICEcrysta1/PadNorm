//! 可选择按钮和分段选项只在选中时去掉描边。

use super::button;
use super::navigation;
use crate::style::Style;

pub(crate) fn selectable_style(palette: Style, status: button::Status) -> button::Style {
    let mut style = navigation::style(palette, status);
    if status != button::Status::Selected {
        style.border.color = palette.outline_secondary;
        style.border.width = palette.dimensions.outline_width;
    }
    style
}
