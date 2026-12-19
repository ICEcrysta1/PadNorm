//! 滑块的数值编辑、轨道交互与默认外观。

use std::ops::RangeInclusive;

use iced::Border;
use iced::Element;
use iced::Fill;
use iced::widget::Slider;
use iced::widget::column;
use iced::widget::container;
use iced::widget::progress_bar;
use iced::widget::row;
use iced::widget::slider as native_slider;
use iced::widget::stack;

use super::number_input::number_input;
use crate::style::Style;
use crate::text::label;

pub fn parallel<'a, Message: 'a>(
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

/// 拖动或提交数值时通知调用方。未提供消息或范围长度为零时显示只读轨道。
pub fn view<'a, Message: Clone + 'a>(
    palette: impl Into<Style>,
    heading: impl Into<Element<'a, Message>>,
    range: RangeInclusive<f32>,
    value: f32,
    step: f32,
    display: String,
    on_change: Option<impl Fn(f32) -> Message + Clone + 'a>,
) -> Element<'a, Message> {
    let palette = palette.into();
    let dimensions = palette.dimensions;
    let (range, value, on_change) = if range.start() == range.end() {
        // 避免原生轨道计算零长度范围。
        (0.0..=1.0, 0.0, None)
    } else {
        (range, value, on_change)
    };

    // 轨道贴齐字段底边。编辑和只读使用同一条轨道，拖动仍覆盖完整命中区。
    let opacity = if on_change.is_some() { 1.0 } else { 0.5 };
    let rail = container(
        progress_bar(range.clone(), value)
            .girth(dimensions.slider_rail_thickness)
            .style(move |_| progress_bar::Style {
                background: palette.control_outline.scale_alpha(opacity).into(),
                bar: palette.blue.scale_alpha(opacity).into(),
                border: Border {
                    radius: palette.radius,
                    ..Border::default()
                },
            }),
    )
    .width(Fill)
    .align_bottom(dimensions.slider_height);
    let (number, track): (_, Element<'a, Message>) = if let Some(change) = on_change {
        let slider = Slider::new(range.clone(), value, change.clone())
            .step(step)
            .width(Fill)
            .height(dimensions.slider_height)
            .style(|theme, status| {
                let mut style = native_slider::default(theme, status).with_circular_handle(0);
                style.rail.width = 0.0;
                style
            });
        (
            number_input(palette, value, display, range, change),
            stack![rail, slider].into(),
        )
    } else {
        (
            label(palette, display).color(palette.text_tertiary).into(),
            rail.into(),
        )
    };

    row![
        column![heading.into(), track]
            .width(Fill)
            .spacing(dimensions.slider_spacing),
        number,
    ]
    .width(Fill)
    .spacing(dimensions.slider_value_spacing)
    .align_y(iced::Center)
    .into()
}

#[cfg(test)]
#[path = "../../tests/src/fields/slider_test.rs"]
mod tests;
