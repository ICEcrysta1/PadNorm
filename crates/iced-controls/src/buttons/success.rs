//! 成功按钮在操作不可用时降低底色亮度。

use iced::Border;

use super::button;
use crate::style::Style;

pub(super) fn style(palette: Style, status: button::Status) -> button::Style {
    let (background, text_color) = match status {
        button::Status::Disabled => (palette.success.scale_alpha(0.5), palette.secondary),
        button::Status::Active => (palette.success, palette.success_foreground),
        button::Status::Hovered | button::Status::Pressed => {
            (palette.success_outline, palette.success_foreground)
        }
    };
    button::Style {
        background: Some(background.into()),
        text_color,
        border: Border::default().rounded(palette.radius),
        ..button::Style::default()
    }
}
