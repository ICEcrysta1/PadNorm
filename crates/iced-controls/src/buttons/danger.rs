//! 删除和卸载操作在悬浮时切换为实心危险色。

use super::button;
use super::navigation;
use crate::style::Style;

pub(super) fn style(palette: Style, status: button::Status) -> button::Style {
    let mut style = navigation::style(palette, false, status);
    if button::highlighted(status) {
        style.background = Some(palette.danger.into());
    } else {
        style.border.width = palette.dimensions.outline_width;
        style.border.color = palette.danger;
        if status != button::Status::Disabled {
            style.text_color = palette.danger_text;
        }
    }
    style
}
