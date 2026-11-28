//! 通用数值滑条，范围、步长和数值语义由调用方决定。

use std::ops::RangeInclusive;

use iced::Border;
use iced::Color;
use iced::Element;
use iced::Fill;
use iced::widget::Slider;
use iced::widget::column;
use iced::widget::container;
use iced::widget::progress_bar;
use iced::widget::row;
use iced::widget::slider as native_slider;

use super::super::theme::Palette;
use super::input::number_input;
use super::label;

pub(in crate::ui) fn parallel_sliders<'a, Message: 'a>(
    left: Element<'a, Message>,
    right: Element<'a, Message>,
    spacing: f32,
) -> Element<'a, Message> {
    row![container(left).width(Fill), container(right).width(Fill)]
        .width(Fill)
        .spacing(spacing)
        .align_y(iced::Bottom)
        .into()
}

pub(in crate::ui) fn slider<'a, Message: Clone + 'a>(
    palette: Palette,
    heading: impl Into<Element<'a, Message>>,
    range: RangeInclusive<f32>,
    value: f32,
    step: f32,
    display: String,
    on_change: Option<impl Fn(f32) -> Message + Clone + 'a>,
) -> Element<'a, Message> {
    let (range, value, on_change) = if range.start() == range.end() {
        // 相邻控制点会锁定该坐标，避免原生轨道计算零长度范围。
        (0.0..=1.0, 0.0, None)
    } else {
        (range, value, on_change)
    };
    let number = if let Some(change) = on_change.clone() {
        number_input(palette, value, display, range.clone(), change)
    } else {
        label(palette, display).color(palette.blue_text).into()
    };
    column![
        row![container(heading).width(Fill), number]
            .spacing(8)
            .align_y(iced::Center),
        track(palette, range, value, step, on_change),
    ]
    .width(Fill)
    .spacing(5)
    .into()
}

#[expect(clippy::disallowed_methods, reason = "公共滑条负责原生拖动与范围限制")]
fn track<'a, Message: Clone + 'a>(
    palette: Palette,
    range: RangeInclusive<f32>,
    value: f32,
    step: f32,
    on_change: Option<impl Fn(f32) -> Message + 'a>,
) -> Element<'a, Message> {
    let Some(on_change) = on_change else {
        // 原生滑块没有禁用接口；只读时显示同样的轨道，不保留鼠标或键盘交互。
        return container(progress_bar(range, value).girth(4).style(move |_| {
            progress_bar::Style {
                background: palette.control_outline.scale_alpha(0.5).into(),
                bar: palette.blue.scale_alpha(0.5).into(),
                border: Border {
                    radius: 2.0.into(),
                    ..Border::default()
                },
            }
        }))
        .width(Fill)
        .center_y(14)
        .into();
    };
    Slider::new(range, value, on_change)
        .step(step)
        .width(Fill)
        .height(14)
        .style(move |_, _| native_slider::Style {
            rail: native_slider::Rail {
                backgrounds: (palette.blue.into(), palette.control_outline.into()),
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
