//! 侧栏显隐、页面导航和窗口拖动，右侧留给原生窗口按钮。

use iced_controls::Element;
use iced_controls::button;
use iced_controls::graphics::operation_icon;
use iced_controls::interaction::mouse_area;
use iced_controls::layout::Center;
use iced_controls::layout::Fill;
use iced_controls::layout::Padding;
use iced_controls::layout::container;
use iced_controls::layout::row;
use iced_controls::layout::space;

use super::Message;
use super::Titlebar;
use crate::assets::navigation;
use crate::ui::theme::Palette;

impl Titlebar {
    pub(in crate::ui) fn view<'a, M: Clone + 'a>(
        &self,
        palette: Palette,
        sidebar_visible: bool,
        toggle: M,
        [back, forward]: [Option<M>; 2],
        on_window: impl Fn(Message) -> M,
    ) -> Element<'a, M> {
        let control = |icon, action: Option<M>| {
            let color = if action.is_some() {
                palette.text_bright
            } else {
                palette.text_tertiary
            };
            button::view(
                palette,
                operation_icon(icon, 14, color),
                button::Tone::Standard,
            )
            .padding(5)
            .on_press_maybe(action)
        };
        let sidebar = if sidebar_visible {
            navigation::PANEL_LEFT_CLOSE
        } else {
            navigation::PANEL_LEFT_OPEN
        };
        let drag = mouse_area(space().width(Fill).height(Fill))
            .on_press(on_window(Message::Drag))
            .on_double_click(on_window(Message::Maximize));
        let content = row![
            row![
                control(sidebar, Some(toggle)),
                control(navigation::ARROW_LEFT, back),
                control(navigation::ARROW_RIGHT, forward),
            ]
            .spacing(8),
            drag,
        ]
        .align_y(Center)
        .height(self.height)
        .padding(Padding::ZERO.left(8));
        row![
            container(content)
                .width(Fill)
                .style(move |_| container::background(palette.background)),
            space().width(self.buttons_width).height(self.height),
        ]
        .into()
    }
}
