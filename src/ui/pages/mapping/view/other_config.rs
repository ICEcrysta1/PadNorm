//! 映射工作区内其他配置页的标题与分类。

use iced::Element;
use iced::Font;
use iced::Pixels;
use iced::font;
use iced::widget::column;

use crate::i18n::message;
use crate::ui::controls;
use crate::ui::theme;
use crate::ui::theme::Palette;

pub(in crate::ui::pages) fn view<Message: 'static>(palette: Palette) -> Element<'static, Message> {
    let title = message::other_configuration_title();
    let header = column![
        controls::caption(
            palette,
            format!("{}   /   {title}", message::ui_workspace())
        ),
        controls::label(palette, title)
            .font(Font {
                weight: font::Weight::Semibold,
                ..theme::FONT
            })
            .size(24)
            .line_height(Pixels(35.0))
            .color(palette.text_bright),
    ]
    .spacing(5);
    let categories = column![
        controls::caption(palette, message::other_configuration_output_model()),
        controls::caption(palette, message::other_configuration_adaptive_triggers()),
    ]
    .spacing(20);
    controls::list_panel(palette, header, categories)
}
