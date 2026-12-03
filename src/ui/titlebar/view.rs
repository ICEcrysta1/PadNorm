//! 自定义左侧标题栏，并为原生按钮保留透明区域。

use iced_controls::Element;
use iced_controls::interaction::mouse_area;
use iced_controls::layout::Fill;
use iced_controls::layout::Padding;
use iced_controls::layout::alignment;
use iced_controls::layout::container;
use iced_controls::layout::row;
use iced_controls::layout::space;
use iced_controls::style::Font;
use iced_controls::style::font;
use iced_controls::text::text;

use super::Message;
use super::Titlebar;
use crate::ui::theme;
use crate::ui::theme::Palette;

impl Titlebar {
    pub(in crate::ui) fn view(&self, palette: Palette) -> Element<'_, Message> {
        let content = container(
            text(padnorm_i18n::display::APP_BRAND)
                .size(theme::TEXT_SIZE)
                .font(Font {
                    weight: font::Weight::Medium,
                    ..theme::FONT
                })
                .color(palette.text),
        )
        .width(Fill)
        .height(self.height)
        .padding(Padding {
            left: 12.0,
            ..Padding::ZERO
        })
        .align_y(alignment::Vertical::Center)
        .style(move |_| container::background(palette.background));

        row![
            mouse_area(content)
                .on_press(Message::Drag)
                .on_double_click(Message::Maximize),
            // 留出原生窗口按钮区域，由平台绘制和响应。
            space().width(self.buttons_width).height(self.height),
        ]
        .into()
    }
}
