//! 受控开关，使用原生按钮处理点击和禁用，不维护内部开关状态。

use iced::Border;
use iced::Element;
use iced::Fill;
use iced::widget::Space;
use iced::widget::button;
use iced::widget::container;
use iced::widget::row;

use super::super::theme::Palette;
use super::super::theme::{self};

/// 值由调用方维护；没有消息时轨道和滑块同时进入禁用样式。
#[expect(
    clippy::disallowed_methods,
    reason = "公共开关使用原生按钮维持既定交互和尺寸"
)]
pub(in crate::ui) fn toggle<'a, Message: Clone + 'a>(
    palette: Palette,
    value: bool,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    let enabled = on_press.is_some();
    let opacity = if enabled { 1.0 } else { 0.45 };
    // Iced 的 Toggler 固定为 2:1，这里用按钮组合保持设计稿的 30×18 尺寸。
    let knob = container(Space::new().width(12).height(12)).style(move |_| container::Style {
        background: Some(
            if value && enabled {
                theme::ACTIVE_TOGGLE_KNOB
            } else {
                palette.text
            }
            .scale_alpha(opacity)
            .into(),
        ),
        border: Border {
            radius: 6.0.into(),
            ..Border::default()
        },
        ..container::Style::default()
    });
    let space = Space::new().width(Fill);
    let content = if value {
        row![space, knob]
    } else {
        row![knob, space]
    };

    button(content)
        .width(30)
        .height(18)
        .padding(3)
        .on_press_maybe(on_press)
        .style(move |_, status| {
            let background = if value {
                palette.accent_emphasis
            } else {
                palette.control_outline
            };
            button::Style {
                background: Some(
                    match status {
                        button::Status::Disabled => palette.control_hover.scale_alpha(opacity),
                        button::Status::Hovered => {
                            if value {
                                palette.blue
                            } else {
                                palette.outline
                            }
                        }
                        button::Status::Active | button::Status::Pressed => background,
                    }
                    .into(),
                ),
                border: Border {
                    radius: 9.0.into(),
                    ..Border::default()
                },
                ..button::Style::default()
            }
        })
        .into()
}
