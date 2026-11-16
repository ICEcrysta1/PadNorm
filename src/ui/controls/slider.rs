//! 通用数值滑条，范围、步长和数值语义由调用方决定。

use std::ops::RangeInclusive;

use iced::widget::{Slider, container, progress_bar, slider as native_slider};
use iced::{Border, Color, Element, Fill};

use super::super::theme;

pub(in crate::ui) fn slider<'a, Message: Clone + 'a>(
    range: RangeInclusive<f32>,
    value: f32,
    step: f32,
    on_change: Option<impl Fn(f32) -> Message + 'a>,
) -> Element<'a, Message> {
    let Some(on_change) = on_change else {
        // 原生滑块没有禁用接口；只读时显示同样的轨道，不保留鼠标或键盘交互。
        return container(
            progress_bar(range, value)
                .girth(4)
                .style(|_| progress_bar::Style {
                    background: theme::control_outline().scale_alpha(0.5).into(),
                    bar: theme::blue().scale_alpha(0.5).into(),
                    border: Border {
                        radius: 2.0.into(),
                        ..Border::default()
                    },
                }),
        )
        .width(Fill)
        .center_y(14)
        .into();
    };
    Slider::new(range, value, on_change)
        .step(step)
        .width(Fill)
        .height(14)
        .style(|_, _| native_slider::Style {
            rail: native_slider::Rail {
                backgrounds: (theme::blue().into(), theme::control_outline().into()),
                width: 4.0,
                border: Border {
                    radius: 2.0.into(),
                    ..Border::default()
                },
            },
            handle: native_slider::Handle {
                // 稿内只显示轨道；隐藏柄的几何尺寸，使零值和满值也准确填充。
                // 原生滑条仍在完整的 14px 高度内响应点击和拖动。
                shape: native_slider::HandleShape::Circle { radius: 0.0 },
                background: Color::TRANSPARENT.into(),
                border_width: 0.0,
                border_color: Color::TRANSPARENT,
            },
        })
        .into()
}
