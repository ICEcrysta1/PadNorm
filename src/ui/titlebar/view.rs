//! 自定义左侧标题栏，并为 DWM 按钮保留透明区域。

use iced::Element;
use iced::Fill;
use iced::Font;
use iced::Padding;
use iced::alignment;
use iced::font;
use iced::widget::Space;
use iced::widget::container;
use iced::widget::mouse_area;
use iced::widget::row;
use iced::widget::text;

use crate::ui::theme;
use crate::ui::theme::Palette;

use super::Message;
use super::Titlebar;

impl Titlebar {
    pub(in crate::ui) fn view(&self, palette: Palette) -> Element<'_, Message> {
        let content = container(
            text(crate::i18n::APP_BRAND)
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
            // 保持透明，让 DWM 绘制和响应三枚系统按钮。
            Space::new().width(self.buttons_width).height(self.height),
        ]
        .into()
    }
}
