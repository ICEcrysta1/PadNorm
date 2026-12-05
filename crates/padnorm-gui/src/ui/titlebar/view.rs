//! 显示品牌标志和居中的窗口标题，并为原生按钮保留透明区域。

use iced_controls::Element;
use iced_controls::graphics::operation_icon;
use iced_controls::interaction::mouse_area;
use iced_controls::layout::Fill;
use iced_controls::layout::Padding;
use iced_controls::layout::container;
use iced_controls::layout::row;
use iced_controls::layout::space;
use iced_controls::style::Font;
use iced_controls::style::font;
use iced_controls::text::text;

use super::Message;
use super::Titlebar;
use crate::assets::logo;
use crate::ui::theme;
use crate::ui::theme::Palette;

const LOGO_SIZE: u32 = 18;

impl Titlebar {
    pub(in crate::ui) fn view(
        &self,
        palette: Palette,
        title: String,
        logo_left: f32,
    ) -> Element<'_, Message> {
        let logo_padding = logo_left - LOGO_SIZE as f32 * logo::PADNORM_LEFT_INSET_RATIO;
        let logo_width = logo_padding + LOGO_SIZE as f32;
        let side_width = logo_width.max(self.buttons_width);
        let title = container(
            text(title)
                .size(theme::TEXT_SIZE)
                .font(Font {
                    weight: font::Weight::Medium,
                    ..palette.font()
                })
                .color(palette.text),
        )
        .center(Fill)
        // 补齐标志和原生按钮的宽度差，让标题相对整个窗口居中。
        .padding(
            Padding::ZERO
                .left(side_width - logo_width)
                .right(side_width - self.buttons_width),
        );
        let content = container(
            row![
                container(operation_icon(logo::PADNORM, LOGO_SIZE, palette.text))
                    .width(logo_width)
                    .center_y(self.height)
                    .padding(Padding::ZERO.left(logo_padding)),
                title,
            ]
            .height(self.height),
        )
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
