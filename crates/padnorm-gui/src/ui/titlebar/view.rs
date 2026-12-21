//! 左侧导航撑起标题栏，平台提供的窗口按钮填满行高。

use iced_controls::Element;
use iced_controls::button;
use iced_controls::graphics::operation_icon;
use iced_controls::interaction::mouse_area;
use iced_controls::interaction::sensor;
use iced_controls::layout::Center;
use iced_controls::layout::Fill;
use iced_controls::layout::Padding;
use iced_controls::layout::Shrink;
use iced_controls::layout::container;
use iced_controls::layout::row;
use iced_controls::layout::space;
use iced_controls::layout::stack;
use padnorm_platform::window::CaptionAction;

use super::Message;
use super::Titlebar;
use crate::assets::navigation;
use crate::ui::app::theme;
use crate::ui::app::theme::Palette;

impl Titlebar {
    pub(in crate::ui) fn view<'a, M: Clone + 'a>(
        &'a self,
        palette: Palette,
        sidebar_progress: f32,
        toggle: M,
        [back, forward]: [Option<M>; 2],
        close: M,
        on_window: impl Fn(Message) -> M + Copy + 'a,
    ) -> Element<'a, M> {
        let arrow = operation_icon(navigation::PANEL_LEFT_ARROW, 6, None)
            .horizontal_arrow(sidebar_progress);
        let sidebar = stack![
            operation_icon(navigation::PANEL_LEFT, theme::ICON_SIZE, None),
            container(arrow).center(Fill).padding(Padding::ZERO.left(4)),
        ];
        let drag = mouse_area(space().width(Fill).height(Fill))
            .on_press(on_window(Message::Drag))
            .on_double_click(on_window(Message::Maximize));
        let navigation = row![
            button::compact(palette, sidebar).on_press(toggle),
            button::icon(palette, navigation::ARROW_LEFT).on_press_maybe(back),
            button::icon(palette, navigation::ARROW_RIGHT).on_press_maybe(forward),
        ]
        .spacing(8)
        .padding(Padding::new(8.0).right(0));

        let mut bar = row![navigation, drag];
        if let Some(caption) = &self.caption {
            let buttons = &caption.buttons;
            let font = theme::font(buttons.font);
            for (index, control) in buttons.controls.iter().enumerate() {
                let (glyph, action) = match control.action {
                    CaptionAction::Minimize => (control.glyph, on_window(Message::Minimize)),
                    CaptionAction::Maximize { restore } => (
                        if self.maximized {
                            restore
                        } else {
                            control.glyph
                        },
                        on_window(Message::Maximize),
                    ),
                    CaptionAction::Close => (control.glyph, close.clone()),
                };
                let area = button::caption(
                    glyph,
                    button::Caption {
                        font,
                        icon_size: buttons.icon_size,
                        width: buttons.width,
                        background: palette.background,
                        highlight: control.highlight.map(theme::color),
                        hover_alpha: control.hover_alpha,
                        pressed_alpha: control.pressed_alpha,
                        inactive_alpha: buttons.inactive_alpha,
                        focused: self.focused,
                    },
                    &caption.hover[index],
                    move || control.action.is_pressed(),
                    action,
                    |entered| on_window(Message::Hover(index, entered)),
                );
                bar = if matches!(control.action, CaptionAction::Maximize { .. }) {
                    // 将最大化按钮的实际布局交给系统处理贴靠命中。
                    bar.push(
                        sensor(area).on_resize(move |size| on_window(Message::ButtonSize(size))),
                    )
                } else {
                    bar.push(area)
                };
            }
        }
        container(bar.align_y(Center).height(Shrink))
            .width(Fill)
            .style(move |_| container::background(palette.background))
            .into()
    }
}
