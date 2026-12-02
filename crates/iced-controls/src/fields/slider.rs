//! 滑块的数值编辑、轨道交互与默认外观。

use std::ops::RangeInclusive;

use iced::Border;
use iced::Color;
use iced::Element;
use iced::Fill;
use iced::Theme;
use iced::widget::Slider;
use iced::widget::column;
use iced::widget::container;
use iced::widget::progress_bar;
use iced::widget::row;
use iced::widget::slider as native_slider;
use iced::widget::text;
use iced::widget::text_input;

use super::number_input::NumberInputStyle;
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

    let (number, track): (_, Element<'a, Message>) = if let Some(change) = on_change {
        let padding = dimensions.number_input_padding;
        let characters = display
            .chars()
            .count()
            .max(dimensions.number_input_min_chars);
        let width =
            (characters as f32 * palette.text_size * dimensions.number_input_glyph_width_ratio
                + (padding.left + padding.right))
                .ceil();
        let editor = NumberInputStyle {
            width,
            font: palette.font,
            text_size: palette.text_size,
            line_height: text::LineHeight::Absolute(palette.text_line_height.into()),
            padding,
            style: move |theme: &Theme, status| {
                let mut style = super::input::style(palette, theme, status);
                style.border.radius = palette.number_radius;
                if !matches!(status, text_input::Status::Focused { .. }) {
                    style.background = Color::TRANSPARENT.into();
                    style.value = palette.blue_text;
                    if status != text_input::Status::Hovered {
                        style.border.width = 0.0;
                    }
                }
                style
            },
        };
        (
            number_input(editor, value, display, range.clone(), change.clone()),
            Slider::new(range, value, change)
                .step(step)
                .width(Fill)
                .height(dimensions.slider_height)
                .style(move |_, _| native_slider::Style {
                    rail: native_slider::Rail {
                        backgrounds: (palette.blue.into(), palette.control_outline.into()),
                        width: dimensions.slider_rail_thickness,
                        border: Border {
                            radius: palette.slider_radius,
                            ..Border::default()
                        },
                    },
                    handle: native_slider::Handle {
                        shape: native_slider::HandleShape::Circle { radius: 0.0 },
                        background: Color::TRANSPARENT.into(),
                        border_width: 0.0,
                        border_color: Color::TRANSPARENT,
                    },
                })
                .into(),
        )
    } else {
        (
            label(palette, display).color(palette.blue_text).into(),
            container(
                progress_bar(range, value)
                    .girth(dimensions.slider_rail_thickness)
                    .style(move |_| progress_bar::Style {
                        background: palette.control_outline.scale_alpha(0.5).into(),
                        bar: palette.blue.scale_alpha(0.5).into(),
                        border: Border {
                            radius: palette.read_only_slider_radius,
                            ..Border::default()
                        },
                    }),
            )
            .width(Fill)
            .center_y(dimensions.slider_height)
            .into(),
        )
    };

    column![
        row![container(heading).width(Fill), number]
            .spacing(dimensions.slider_header_spacing)
            .align_y(iced::Center),
        track,
    ]
    .width(Fill)
    .spacing(dimensions.slider_spacing)
    .into()
}

#[cfg(test)]
#[path = "../../tests/src/fields/slider_test.rs"]
mod tests;
