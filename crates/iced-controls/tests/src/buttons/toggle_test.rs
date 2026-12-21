use iced::Color;
use iced::advanced::clipboard;
use iced::advanced::renderer::Headless;
use iced::time::Instant;
use iced::window::RedrawRequest::NextFrame;
use iced::window::RedrawRequest::Wait;

use super::*;
use crate::style::Dimensions;
use crate::style::Easing;
use crate::tests::headless_renderer;

#[test]
fn track_dimensions_can_be_overridden_for_one_instance() {
    let custom = Style {
        dimensions: Dimensions {
            toggle_track_size: Size::new(54.0, 26.0),
            ..Dimensions::default()
        },
        ..Style::default()
    };
    for selected in [true, false] {
        let enabled = view(custom, selected, Some(()));
        let disabled = view(custom, selected, None::<()>);
        let size = Size::new(Length::Fixed(54.0), Length::Fixed(26.0));
        assert_eq!(enabled.as_widget().size(), size);
        assert_eq!(disabled.as_widget().size(), size);
    }
    let defaults = view(Style::default(), false, Some(()));
    assert_eq!(
        defaults.as_widget().size(),
        Size::new(Length::Fixed(34.0), Length::Fixed(18.0))
    );
}

#[test]
#[ignore = "需要 GPU 的开关换向与颜色同步回归"]
fn toggle_reverses_from_the_current_frame_after_view_rebuild() {
    let mut renderer = headless_renderer();
    let mut style = Style {
        outline: Color::WHITE,
        outline_secondary: [0.0, 0.0, 1.0].into(),
        dimensions: Dimensions {
            toggle_track_size: Size::new(30.0, 18.0),
            toggle_padding: 3.into(),
            ..Dimensions::default()
        },
        accent: [1.0, 0.0, 0.0].into(),
        foreground_secondary: [0.0, 1.0, 0.0].into(),
        foreground: Color::BLACK,
        active_thumb: Color::WHITE,
        ..Style::default()
    };
    style.toggle_transition.easing = Easing::Linear;
    let half = style.toggle_transition.duration / 2;
    let start = Instant::now();
    let viewport = Rectangle::with_size(style.dimensions.toggle_track_size);
    let mut tree = Tree::empty();
    let mut frame = |value, step| {
        let mut control = view(style, value, Some(()));
        tree.diff(&control);
        let node = control.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, viewport.size()),
        );
        let mut messages = Vec::new();
        let mut shell = Shell::new(&mut messages);
        control.as_widget_mut().update(
            &mut tree,
            &Event::Window(window::Event::RedrawRequested(start + half * step)),
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &renderer,
            &mut clipboard::Null,
            &mut shell,
            &viewport,
        );
        let mut snapshot = |cursor| {
            renderer.reset(viewport);
            control.as_widget().draw(
                &tree,
                &mut renderer,
                &Theme::Dark,
                &renderer::Style::default(),
                Layout::new(&node),
                cursor,
                &viewport,
            );
            Headless::screenshot(&mut renderer, Size::new(30, 18), 1.0, Color::BLACK)
        };
        let pixels = snapshot(mouse::Cursor::Unavailable);
        let hovered = snapshot(mouse::Cursor::Available(viewport.center()));
        let hover_row = &hovered.as_chunks::<4>().0[9 * 30..10 * 30];
        // 绿色定位滑块，轨道红色和滑块蓝色应同步变化。
        let row = &pixels.as_chunks::<4>().0[9 * 30..10 * 30];
        assert_eq!(&hover_row[1..29], &row[1..29], "悬浮仅改变关闭开关的描边");
        if !value && step == 0 {
            assert_eq!(hover_row[29], [255; 4]);
            // 关闭时最外侧一像素是内描边，紧邻的轨道内部透出底色。
            assert_eq!(row[29], [0, 0, 255, 255]);
            assert_eq!(row[28], [0, 0, 0, 255]);
        } else if value && step == 6 {
            assert_eq!(pixels, hovered);
            assert_eq!(row[29], [255, 0, 0, 255]);
            assert_eq!(row[21], [255; 4], "亮色主题的黑色文字不应染黑滑块");
        }
        let left = row.iter().position(|p| p[1] > 200).unwrap();
        (left, row[28][0], row[left + 6][2], shell.redraw_request())
    };
    let off = frame(false, 0);
    assert_eq!(off, (3, 0, 0, Wait));
    assert_eq!(frame(true, 0), (3, 0, 0, NextFrame));
    let middle = frame(true, 1);
    assert!(matches!(middle, (9, 1..=254, 1..=254, NextFrame)));
    // 轨道从透明渐入，滑块在两个实色间做线性色彩插值。
    assert!(middle.1.abs_diff(128) <= 1);
    assert_eq!(
        middle.2,
        mix(style.foreground_secondary, style.active_thumb, 0.5).into_rgba8()[2]
    );
    assert_eq!(frame(false, 1), middle);
    assert_eq!(frame(false, 3), off);
    frame(true, 4);
    assert_eq!(frame(true, 6), (15, 255, 255, Wait));
}
