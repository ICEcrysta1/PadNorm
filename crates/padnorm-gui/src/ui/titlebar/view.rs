//! 左侧导航撑起标题栏，平台提供的窗口按钮填满行高。
use std::time::Instant;

use iced_controls::Element;
use iced_controls::button;
use iced_controls::graphics::operation_icon;
use iced_controls::interaction::mouse_area;
use iced_controls::interaction::sensor;
use iced_controls::layout::Center;
use iced_controls::layout::Fill;
use iced_controls::layout::Padding;
use iced_controls::layout::Pixels;
use iced_controls::layout::Shrink;
use iced_controls::layout::container;
use iced_controls::layout::pin;
use iced_controls::layout::row;
use iced_controls::layout::space;
use iced_controls::layout::stack;
use iced_controls::style::Color;
use iced_controls::text::text;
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
        let control = |icon: Element<'a, M>, action: Option<M>| {
            button::view(palette, icon, button::Tone::Standard)
                .padding(5)
                .on_press_maybe(action)
        };
        let history = |icon, action: Option<M>| {
            let color = if action.is_some() {
                palette.text_bright
            } else {
                palette.text_tertiary
            };
            control(operation_icon(icon, 14, color).into(), action)
        };
        let arrow = operation_icon(navigation::PANEL_LEFT_ARROW, 6, palette.text_bright)
            .horizontal_arrow(sidebar_progress);
        let sidebar = stack![
            operation_icon(navigation::PANEL_LEFT, 14, palette.text_bright),
            pin(arrow).x(6).y(4),
        ];
        let drag = mouse_area(space().width(Fill).height(Fill))
            .on_press(on_window(Message::Drag))
            .on_double_click(on_window(Message::Maximize));
        let navigation = row![
            control(sidebar.into(), Some(toggle)),
            history(navigation::ARROW_LEFT, back),
            history(navigation::ARROW_RIGHT, forward),
        ]
        .spacing(8)
        .padding(Padding::new(8.0).right(0));

        let mut bar = row![navigation, drag];
        if let Some(caption) = &self.caption {
            let buttons = &caption.buttons;
            let font = theme::font(buttons.font);
            let contrast = |color: Color| {
                if color.relative_luminance() > 0.179 {
                    Color::BLACK
                } else {
                    Color::WHITE
                }
            };
            let ink = contrast(palette.background);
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
                let highlight = control.highlight.map(theme::color);
                let button = button::view(
                    palette,
                    container(
                        text(glyph)
                            .font(font)
                            .size(buttons.icon_size)
                            .line_height(Pixels(buttons.icon_size)),
                    )
                    .center(Fill),
                    button::Tone::Text,
                )
                .width(buttons.width)
                .height(Fill)
                .padding(0)
                .style(move |_, status| {
                    let hover = caption.hover[index].interpolate(0.0_f32, 1.0, Instant::now());
                    let pressed = status == button::Status::Pressed
                        || (status == button::Status::Hovered && control.action.is_pressed());
                    let background = highlight.unwrap_or(ink).scale_alpha(if pressed {
                        control.pressed_alpha
                    } else {
                        control.hover_alpha * hover
                    });
                    let foreground = if pressed || hover > 0.5 {
                        highlight.map_or(ink, contrast)
                    } else {
                        ink
                    };
                    button::Style {
                        background: Some(background.into()),
                        text_color: foreground.scale_alpha(if self.focused || pressed {
                            1.0
                        } else {
                            buttons.inactive_alpha + (1.0 - buttons.inactive_alpha) * hover
                        }),
                        ..button::Style::default()
                    }
                })
                .on_press(action);
                let area = mouse_area(button)
                    .on_enter(on_window(Message::Hover(index, true)))
                    .on_exit(on_window(Message::Hover(index, false)));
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
