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
pub use iced::widget::progress_bar;
use iced::widget::row;
pub use iced::widget::slider as native_slider;
use iced::widget::text;
use iced::widget::text_input;

pub use super::number_input::NumberInputStyle;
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
    let padding = dimensions.number_input_padding;
    let characters = display
        .chars()
        .count()
        .max(dimensions.number_input_min_chars);
    let width = (characters as f32 * palette.text_size * dimensions.number_input_glyph_width_ratio
        + (padding.left + padding.right))
        .ceil();
    with_style(
        heading,
        SliderValue {
            range,
            value,
            step,
            display,
        },
        on_change,
        move |display| label(palette, display).color(palette.blue_text).into(),
        SliderStyle {
            editor: NumberInputStyle {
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
            },
            track: move |_: &Theme, _| native_slider::Style {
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
            },
            read_only_track: move |_: &Theme| progress_bar::Style {
                background: palette.control_outline.scale_alpha(0.5).into(),
                bar: palette.blue.scale_alpha(0.5).into(),
                border: Border {
                    radius: palette.read_only_slider_radius,
                    ..Border::default()
                },
            },
            track_height: dimensions.slider_height,
            read_only_girth: dimensions.slider_rail_thickness,
            header_spacing: dimensions.slider_header_spacing,
            spacing: dimensions.slider_spacing,
        },
    )
}

pub struct SliderValue {
    pub range: RangeInclusive<f32>,
    pub value: f32,
    pub step: f32,
    pub display: String,
}

pub struct SliderStyle<Editor, Track, ReadOnlyTrack> {
    pub editor: NumberInputStyle<Editor>,
    pub track: Track,
    pub read_only_track: ReadOnlyTrack,
    pub track_height: f32,
    pub read_only_girth: f32,
    pub header_spacing: f32,
    pub spacing: f32,
}

/// 拖动或提交数值时通知调用方。未提供消息或范围长度为零时显示只读轨道。
#[expect(clippy::disallowed_methods, reason = "数值滑块使用原生轨道处理拖动")]
pub fn with_style<'a, Message: Clone + 'a>(
    heading: impl Into<Element<'a, Message>>,
    value: SliderValue,
    on_change: Option<impl Fn(f32) -> Message + Clone + 'a>,
    read_only_value: impl FnOnce(String) -> Element<'a, Message>,
    style: SliderStyle<
        impl Fn(&Theme, text_input::Status) -> text_input::Style + Clone + 'a,
        impl Fn(&Theme, native_slider::Status) -> native_slider::Style + 'a,
        impl Fn(&Theme) -> progress_bar::Style + 'a,
    >,
) -> Element<'a, Message> {
    let SliderValue {
        range,
        value,
        step,
        display,
    } = value;
    let (range, value, on_change) = if range.start() == range.end() {
        // 避免原生轨道计算零长度范围。
        (0.0..=1.0, 0.0, None)
    } else {
        (range, value, on_change)
    };

    let (number, track): (_, Element<'a, Message>) = if let Some(change) = on_change {
        (
            number_input(style.editor, value, display, range.clone(), change.clone()),
            Slider::new(range, value, change)
                .step(step)
                .width(Fill)
                .height(style.track_height)
                .style(style.track)
                .into(),
        )
    } else {
        (
            read_only_value(display),
            container(
                progress_bar(range, value)
                    .girth(style.read_only_girth)
                    .style(style.read_only_track),
            )
            .width(Fill)
            .center_y(style.track_height)
            .into(),
        )
    };

    column![
        row![container(heading).width(Fill), number]
            .spacing(style.header_spacing)
            .align_y(iced::Center),
        track,
    ]
    .width(Fill)
    .spacing(style.spacing)
    .into()
}

#[cfg(test)]
#[path = "../../tests/src/fields/slider_test.rs"]
mod tests;
