//! 成功按钮在操作不可用时降低底色亮度。

use iced::Border;

use super::button;
use crate::style::Style;

pub(super) fn style(palette: Style, status: button::Status) -> button::Style {
    let (background, text_color) = if status == button::Status::Disabled {
        (palette.success_inactive, palette.foreground_secondary)
    } else {
        (palette.success, palette.foreground)
    };
    button::Style {
        background: Some(background.into()),
        text_color,
        border: Border::default().rounded(palette.radius),
        ..button::Style::default()
    }
}
