//! 滑块的数值编辑、轨道交互与默认外观。

use std::ops::RangeInclusive;

use iced::Border;
use iced::Fill;
use iced::widget::Slider;
use iced::widget::column;
use iced::widget::container;
use iced::widget::progress_bar;
use iced::widget::row;
use iced::widget::slider as native_slider;
use iced::widget::stack;

use super::number_input::number_input;
use crate::Element;
use crate::style::Style;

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

pub struct Display {
    pub text: String,
    /// 包含精度及单位的排版样本，独立于当前值。
    pub width_sample: String,
}

/// 拖动或提交数值时通知调用方。未提供消息或范围长度为零时显示只读轨道。
pub fn view<'a, Message: Clone + 'a>(
    palette: impl Into<Style>,
    heading: impl Into<Element<'a, Message>>,
    range: RangeInclusive<f32>,
    value: f32,
    step: f32,
    display: Display,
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
    let number = number_input(palette, value, display, range.clone(), on_change.clone());

    // 轨道贴齐字段底边。编辑和只读使用同一条轨道，拖动仍覆盖完整命中区。
    let opacity = if on_change.is_some() { 1.0 } else { 0.5 };
    let rail = container(
        progress_bar(range.clone(), value)
            .girth(dimensions.slider_rail_thickness)
            .style(move |_| progress_bar::Style {
                background: palette.outline_secondary.scale_alpha(opacity).into(),
                bar: palette.accent.scale_alpha(opacity).into(),
                border: Border {
                    radius: palette.radius,
                    ..Border::default()
                },
            }),
    )
    .width(Fill)
    .align_bottom(dimensions.slider_height);
    let track: Element<'a, Message> = if let Some(change) = on_change {
        let slider = Slider::new(range, value, change)
            .step(step)
            .width(Fill)
            .height(dimensions.slider_height)
            .style(|theme, status| {
                let mut style = native_slider::default(theme, status).with_circular_handle(0);
                style.rail.width = 0.0;
                style
            });
        stack![rail, slider].into()
    } else {
        rail.into()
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
