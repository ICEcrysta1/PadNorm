//! 删除和卸载保持透明底，悬浮时加亮红色描边和前景。

use iced::Border;

use super::button;
use crate::style::Style;

pub(super) fn style(palette: Style, status: button::Status) -> button::Style {
    let (color, text_color) = if status.highlighted() {
        (palette.danger, palette.foreground)
    } else {
        (palette.danger_inactive, palette.foreground_secondary)
    };
    button::Style {
        border: Border {
            color,
            width: palette.dimensions.outline_width,
            radius: palette.radius,
        },
        text_color,
        ..button::Style::default()
    }
}
