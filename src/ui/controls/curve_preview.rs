//! 通用归一化曲线预览；曲线采样和边界语义由调用页面提供。

use std::fmt::Write as _;

use iced::widget::{column, container, responsive, row, svg};
use iced::{Border, Color, Element, Fill, Shrink, Size};

use super::super::theme;
use super::{Graphic, caption};

pub(in crate::ui) fn curve_preview<Message: 'static>(
    points: &[[f64; 2]],
    boundaries: [f64; 2],
    legends: [String; 2],
) -> Element<'static, Message> {
    let [start_legend, end_legend] = legends;
    let points = points.to_vec();
    let graph = responsive(move |size| {
        let size = Size::new(size.width, size.width);
        Graphic::new(plot(&points, boundaries, size), size).into()
    })
    .width(Fill)
    .height(Shrink);
    container(
        column![
            row![
                caption(i18n!(mapping_curve_output)).width(Fill),
                caption("100%")
            ],
            graph,
            row![
                caption("0").width(Fill),
                caption(i18n!(mapping_curve_input))
            ],
            row![
                caption(start_legend).color(theme::warning()).width(Fill),
                caption(end_legend).color(theme::blue_text()),
            ],
        ]
        .spacing(8)
        .width(Fill),
    )
    .padding(12)
    .width(Fill)
    .style(|_| container::Style {
        background: Some(theme::background().into()),
        border: Border {
            color: theme::control_outline(),
            width: 1.0,
            radius: 6.0.into(),
        },
        ..container::Style::default()
    })
    .into()
}

fn plot(points: &[[f64; 2]], boundaries: [f64; 2], size: Size) -> svg::Handle {
    let width = f64::from(size.width);
    let height = f64::from(size.height);
    let [start, end] = boundaries.map(|value| value * width);
    let warning = color(theme::warning());
    let blue = color(theme::curve());
    let end_color = color(theme::blue_text());
    let grid = color(theme::control_outline());
    let axis = color(theme::axis());
    let background = color(theme::background());
    let view_width = width + 2.0;
    let view_height = height + 2.0;
    let mut image = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-1 -1 {view_width} {view_height}" width="{width}" height="{height}" preserveAspectRatio="none"><rect x="-1" y="-1" width="{view_width}" height="{view_height}" fill="{background}"/><rect width="{start}" height="{height}" fill="{warning}" fill-opacity="0.15"/><rect x="{end}" width="{}" height="{height}" fill="{blue}" fill-opacity="0.10"/>"#,
        width - end,
    );
    for fraction in [0.25, 0.5, 0.75, 1.0] {
        let x = fraction * width;
        let y = fraction * height;
        write!(
            image,
            r#"<path d="M{x} 0V{height}M0 {y}H{width}" fill="none" stroke="{grid}" stroke-opacity="0.55"/>"#,
        )
        .unwrap();
    }
    write!(
        image,
        r#"<path d="M0 0V{height}H{width}" fill="none" stroke="{axis}"/><path d="M{start} 0V{height}" stroke="{warning}" stroke-dasharray="5 5"/><path d="M{end} 0V{height}" stroke="{end_color}" stroke-dasharray="5 5"/>"#,
    )
    .unwrap();
    if !points.is_empty() {
        image.push_str(r#"<path d=""#);
        for (index, [input, output]) in points.iter().copied().enumerate() {
            let command = if index == 0 { 'M' } else { 'L' };
            write!(
                image,
                "{command}{:.4} {:.4}",
                input * width,
                (1.0 - output) * height,
            )
            .unwrap();
        }
        write!(
            image,
            r#"" fill="none" stroke="{blue}" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#,
        )
        .unwrap();
    }
    image.push_str("</svg>");
    svg::Handle::from_memory(image.into_bytes())
}

fn color(value: Color) -> String {
    let [red, green, blue, _] = value.into_rgba8();
    format!("#{red:02X}{green:02X}{blue:02X}")
}
