use std::time::Duration;

use iced_controls::style::Easing;

use super::*;

fn widths(layout: &Layout) -> [f32; 3] {
    let window = layout.saved();
    [window.left_width, window.main_width, window.right_width]
}

#[test]
fn sidebar_reverses_in_place_and_keeps_the_saved_width() {
    let mut layout = Layout::new(WindowLayout::default());
    let saved = layout.saved();
    let start = Instant::now();
    let transition = Transition {
        duration: Duration::from_millis(200),
        easing: Easing::Linear,
    };
    let half = start + transition.duration / 2;
    layout.toggle_sidebar(start, transition);
    assert!(layout.sidebar_moving());
    layout.advance_sidebar(half, transition);
    assert_eq!(layout.sidebar_progress(), 0.5);
    assert_eq!(layout.workspace_width(), 1140.0);
    layout.toggle_sidebar(half, transition);
    assert_eq!(layout.workspace_width(), 1140.0);
    layout.advance_sidebar(half + transition.duration, transition);
    assert!(!layout.sidebar_moving());
    assert_eq!(layout.workspace_width(), 1016.0);
    let now = half + transition.duration;
    layout.toggle_sidebar(now, transition);
    layout.advance_sidebar(now + transition.duration, transition);
    assert_eq!(layout.workspace_width(), 1264.0);
    assert!(!layout.sidebar_moving());
    assert_eq!(layout.saved(), saved);
    layout.toggle_sidebar(
        now + transition.duration,
        Transition {
            duration: Duration::ZERO,
            ..transition
        },
    );
    assert_eq!(layout.workspace_width(), 1016.0);
    assert!(!layout.sidebar_moving());
}

#[test]
fn resizing_preserves_other_sidebar_and_minimum_widths() {
    let mut layout = Layout::new(WindowLayout::default());
    assert_eq!(layout.size(), Size::new(1280.0, 720.0));
    assert_eq!(widths(&layout), [256.0, 700.0, 316.0]);
    assert_eq!(layout.workspace_width(), 1016.0);
    for width in [
        1272.0,
        MIN_BODY_WIDTH,
        MIN_BODY_WIDTH + 0.25,
        MIN_BODY_WIDTH + 0.5,
        MIN_BODY_WIDTH + 0.75,
        2384.0,
    ] {
        layout.update(Message::Resized(Size::new(width + BODY_PADDING, 720.0)));
        for (resize, unchanged) in [
            (Message::Sidebar as fn(f32) -> Message, 2),
            (Message::Properties, 0),
        ] {
            for ratio in [0.3, 1.0, 0.0, 0.6] {
                let before = widths(&layout);
                layout.update(resize(ratio));
                let after = widths(&layout);
                assert_eq!(before[unchanged], after[unchanged]);
                assert!(
                    after
                        .into_iter()
                        .zip([MIN_LEFT_WIDTH, MIN_MAIN_WIDTH, MIN_RIGHT_WIDTH])
                        .all(|(value, min)| value >= min)
                );
                assert_eq!(after.iter().sum::<f32>(), width);
                let remaining = |split: &Split, width, min| {
                    split
                        .state
                        .layout()
                        .pane_regions(0.0, min, Size::new(width, 672.0))[&split.second]
                        .width
                };
                let workspace = remaining(&layout.outer, width, MIN_LEFT_WIDTH);
                assert_eq!(workspace, after[1] + after[2]);
                assert!(
                    (remaining(&layout.inner, workspace, MIN_RIGHT_WIDTH) - after[2]).abs() <= 0.5
                );
            }
        }
    }
}

#[test]
fn shrinking_window_preserves_minimum_content_width() {
    for left in [MIN_LEFT_WIDTH, 520.0, 1400.0] {
        let mut layout = Layout::new(WindowLayout {
            left_width: left,
            main_width: MIN_MAIN_WIDTH,
            right_width: 2100.0 - left - MIN_MAIN_WIDTH,
            height: 720.0,
        });
        for extra in [100.0, 0.75, 0.5, 0.25, 0.0] {
            let width = MIN_WINDOW_SIZE.width + extra;
            layout.update(Message::Resized(Size::new(width, 720.0)));
            let [left, main, right] = widths(&layout);
            assert!(left >= MIN_LEFT_WIDTH);
            assert!(right >= MIN_RIGHT_WIDTH);
            assert_eq!(main, MIN_MAIN_WIDTH);
            assert_eq!(layout.size().width, width);
        }
    }
}

#[test]
fn saved_panel_widths_restore_window_size_without_height_drift() {
    let window = WindowLayout {
        left_width: 310.0,
        main_width: 950.0,
        right_width: 500.5,
        height: 880.0,
    };
    let layout = Layout::new(window);
    let size = layout.size();
    assert_eq!(size, Size::new(1768.5, window.height));
    assert_eq!(widths(&layout), [310.0, 950.0, 500.5]);

    let small = WindowLayout {
        left_width: -1.0,
        main_width: 0.0,
        right_width: MIN_RIGHT_WIDTH - 1.0,
        height: 1.0,
    };
    let layout = Layout::new(small);
    let size = layout.size();
    assert_eq!(size, MIN_WINDOW_SIZE);
    assert_eq!(
        widths(&layout),
        [MIN_LEFT_WIDTH, MIN_MAIN_WIDTH, MIN_RIGHT_WIDTH]
    );
}

#[test]
fn window_resizing_changes_main_before_shrinking_sidebars() {
    let mut layout = Layout::new(WindowLayout {
        left_width: 360.0,
        main_width: 1164.0,
        right_width: 480.0,
        height: 820.0,
    });
    for width in [2020.0, 1820.0] {
        let size = Size::new(width, 772.0);
        layout.update(Message::Resized(Size::new(
            size.width + BODY_PADDING,
            size.height,
        )));
        let [left, main, right] = widths(&layout);
        assert_eq!([left, right], [360.0, 480.0]);
        assert_eq!(main, width - left - right);
    }
    // 125% DPI下逐个物理像素缩放，取整误差不能累积到侧栏目标。
    for step in 0..100 {
        let size = Size::new(1820.0 + step as f32 * 0.8, 772.0);
        layout.update(Message::Resized(Size::new(
            size.width + BODY_PADDING,
            size.height,
        )));
        let [left, _, right] = widths(&layout);
        assert_eq!(left, 360.0);
        assert!((right - 480.0).abs() < 1.0);
    }

    let size = Size::new(MIN_BODY_WIDTH + 80.0, 772.0);
    layout.update(Message::Resized(Size::new(
        size.width + BODY_PADDING,
        size.height,
    )));
    let [left, main, right] = widths(&layout);
    assert_eq!(main, MIN_MAIN_WIDTH);
    assert!((MIN_LEFT_WIDTH..360.0).contains(&left));
    assert!((MIN_RIGHT_WIDTH..480.0).contains(&right));

    let size = Size::new(MIN_BODY_WIDTH, 672.0);
    layout.update(Message::Resized(Size::new(
        size.width + BODY_PADDING,
        size.height,
    )));
    assert_eq!(
        widths(&layout),
        [MIN_LEFT_WIDTH, MIN_MAIN_WIDTH, MIN_RIGHT_WIDTH]
    );

    let size = Size::new(1628.0, 772.0);
    layout.update(Message::Resized(Size::new(
        size.width + BODY_PADDING,
        size.height,
    )));
    let main = size.width - MIN_LEFT_WIDTH - MIN_RIGHT_WIDTH;
    assert_eq!(widths(&layout), [MIN_LEFT_WIDTH, main, MIN_RIGHT_WIDTH]);
}
