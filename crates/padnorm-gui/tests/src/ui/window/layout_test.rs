use std::time::Duration;

use iced_controls::style::Easing;

use super::*;

fn widths(layout: &Layout) -> [f32; 3] {
    let window = layout.saved();
    [
        window.sidebar_width,
        window.mapping.main_width,
        window.mapping.properties_width,
    ]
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
fn collapsed_sidebar_gives_extra_space_to_plugin_details_and_saves_the_list_width() {
    let mut layout = Layout::new(WindowLayout::default());
    let now = Instant::now();
    let transition = Transition {
        duration: Duration::ZERO,
        easing: Easing::Linear,
    };
    let details_width = |layout: &Layout| {
        let size = Size::new(layout.workspace_width(), 672.0);
        let split = &layout.plugin;
        split
            .state
            .layout()
            .pane_regions(0.0, MIN_PLUGIN.main_width, size)[&split.second]
            .width
    };
    layout.toggle_sidebar(now, transition);
    assert_eq!(details_width(&layout), 968.0);
    layout.update(Page::Plugin, Message::Properties(0.3));
    assert_eq!(details_width(&layout), 885.0);
    let saved = layout.saved();
    assert_eq!(saved.plugin.main_width, 379.0);
    assert_eq!(saved.plugin.properties_width, 637.0);
    assert_eq!(details_width(&Layout::new(saved)), 637.0);
    layout.toggle_sidebar(now, transition);
    assert_eq!(details_width(&layout), 637.0);
    layout.toggle_sidebar(now, transition);
    assert_eq!(details_width(&layout), 885.0);
}

#[test]
fn unsplit_pages_keep_hidden_widths_when_resizing() {
    let mut layout = Layout::new(WindowLayout::default());
    layout.update(Page::Mapping, Message::Properties(0.4));
    let original = layout.saved();
    for page in [Page::Setting, Page::OtherConfig] {
        layout.update(page, Message::Resized(Size::new(1200.0, 720.0)));
        let narrow = layout.saved();
        assert_eq!(narrow.sidebar_width, original.sidebar_width);
        assert_eq!(narrow.mapping.properties_width, 468.0);
        assert_eq!(narrow.plugin.properties_width, 640.0);
        layout.update(
            page,
            Message::Resized(Size::new(original.width, original.height)),
        );
        assert_eq!(layout.saved(), original);
    }
}

#[test]
fn page_splits_are_independent_and_share_the_sidebar() {
    let mut layout = Layout::new(WindowLayout::default());
    assert_eq!(layout.size(), Size::new(1280.0, 720.0));
    assert_eq!(widths(&layout), [256.0, 700.0, 316.0]);
    assert_eq!(layout.workspace_width(), 1016.0);
    let initial = layout.saved();
    assert_eq!(initial.plugin.main_width, 296.0);
    assert_eq!(initial.plugin.properties_width, 720.0);
    layout.update(Page::Plugin, Message::Properties(400.0 / 1016.0));
    let plugin = layout.saved().plugin;
    assert_eq!(plugin.main_width, 400.0);
    assert_eq!(layout.saved().mapping, initial.mapping);
    layout.update(Page::Mapping, Message::Properties(0.4));
    assert_eq!(layout.saved().plugin, plugin);
    assert_eq!(layout.saved().mapping.properties_width, 548.0);
    layout.update(Page::Plugin, Message::Sidebar(300.0 / 1272.0));
    assert_eq!(widths(&layout), [300.0, MIN_MAIN_WIDTH, 504.0]);
    assert_eq!(layout.saved().plugin.main_width, 400.0);
    assert_eq!(layout.saved().plugin.properties_width, 572.0);
    assert_eq!(Layout::new(layout.saved()).saved(), layout.saved());
}

#[test]
fn resizing_preserves_minimum_widths_on_both_pages() {
    let mut layout = Layout::new(WindowLayout::default());
    for width in [
        1272.0,
        MIN_BODY_WIDTH,
        MIN_BODY_WIDTH + 0.25,
        MIN_BODY_WIDTH + 0.5,
        MIN_BODY_WIDTH + 0.75,
        2384.0,
    ] {
        for active in [Page::Mapping, Page::Plugin] {
            layout.update(
                active,
                Message::Resized(Size::new(width + BODY_PADDING, 720.0)),
            );
            for ratio in [0.3, 1.0, 0.0, 0.6] {
                layout.update(active, Message::Sidebar(ratio));
                let left = layout.saved().sidebar_width;
                layout.update(active, Message::Properties(ratio));
                let after = layout.saved();
                assert!(left >= MIN_LEFT_WIDTH);
                assert_eq!(left, after.sidebar_width);
                let remaining = |split: &Split, width, min| {
                    split
                        .state
                        .layout()
                        .pane_regions(0.0, min, Size::new(width, 672.0))[&split.second]
                        .width
                };
                let workspace = remaining(&layout.outer, width, MIN_LEFT_WIDTH);
                assert_eq!(workspace, width - left);
                for (split, page, min) in [
                    (&layout.mapping, after.mapping, MIN_MAPPING),
                    (&layout.plugin, after.plugin, MIN_PLUGIN),
                ] {
                    assert_eq!(page.width(), workspace);
                    assert!(page.main_width >= min.main_width);
                    assert!(page.properties_width >= min.properties_width);
                    let right =
                        remaining(split, workspace, min.main_width.min(min.properties_width));
                    assert!((right - page.properties_width).abs() <= 0.5);
                }
            }
        }
    }
}

#[test]
fn shrinking_window_preserves_minimum_content_width() {
    for left in [MIN_LEFT_WIDTH, 520.0, 1400.0] {
        let mut layout = Layout::new(WindowLayout {
            width: 2100.0 + BODY_PADDING,
            sidebar_width: left,
            mapping: PageLayout {
                main_width: MIN_MAIN_WIDTH,
                properties_width: 2100.0 - left - MIN_MAIN_WIDTH,
            },
            ..WindowLayout::default()
        });
        for extra in [100.0, 0.75, 0.5, 0.25, 0.0] {
            let width = MIN_WINDOW_SIZE.width + extra;
            layout.update(Page::Mapping, Message::Resized(Size::new(width, 720.0)));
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
        width: 1768.5,
        sidebar_width: 310.0,
        mapping: PageLayout {
            main_width: 950.0,
            properties_width: 500.5,
        },
        height: 880.0,
        ..WindowLayout::default()
    };
    let layout = Layout::new(window);
    let size = layout.size();
    assert_eq!(size, Size::new(1768.5, window.height));
    assert_eq!(widths(&layout), [310.0, 950.0, 500.5]);

    let small = WindowLayout {
        width: 0.0,
        sidebar_width: -1.0,
        height: 1.0,
        ..WindowLayout::default()
    };
    let layout = Layout::new(small);
    let size = layout.size();
    assert_eq!(size, MIN_WINDOW_SIZE);
    assert_eq!(
        widths(&layout),
        [MIN_LEFT_WIDTH, MIN_MAIN_WIDTH, MIN_RIGHT_WIDTH]
    );
    assert_eq!(layout.saved().plugin.main_width, MIN_PLUGIN.main_width);
}

#[test]
fn plugin_resizing_changes_details_before_shrinking_navigation_and_list() {
    let mut layout = Layout::new(WindowLayout::default());
    layout.update(Page::Plugin, Message::Resized(MIN_WINDOW_SIZE));
    assert_eq!(layout.saved().plugin.main_width, MIN_PLUGIN.main_width);

    let mut layout = Layout::new(WindowLayout::default());
    layout.update(Page::Plugin, Message::Properties(400.0 / 1016.0));
    for (width, navigation, list, details) in [
        (1440.0, 256.0, 400.0, 776.0),
        (1200.0, 256.0, 400.0, 536.0),
        (1132.0, 256.0, 400.0, 468.0),
        // 详情已到下限，导航和列表各保留一半余量。
        (1066.0, 242.0, 348.0, 468.0),
    ] {
        layout.update(Page::Plugin, Message::Resized(Size::new(width, 720.0)));
        let saved = layout.saved();
        assert_eq!(saved.sidebar_width, navigation);
        assert_eq!(saved.plugin.main_width, list);
        assert_eq!(saved.plugin.properties_width, details);
    }
}

#[test]
fn mapping_resizing_changes_main_before_shrinking_sidebars() {
    let mut layout = Layout::new(WindowLayout {
        width: 2004.0 + BODY_PADDING,
        sidebar_width: 360.0,
        mapping: PageLayout {
            main_width: 1164.0,
            properties_width: 480.0,
        },
        height: 820.0,
        ..WindowLayout::default()
    });
    for width in [2020.0, 1820.0] {
        let size = Size::new(width, 772.0);
        layout.update(
            Page::Mapping,
            Message::Resized(Size::new(size.width + BODY_PADDING, size.height)),
        );
        let [left, main, right] = widths(&layout);
        assert_eq!([left, right], [360.0, 480.0]);
        assert_eq!(main, width - left - right);
    }
    // 125% DPI下逐个物理像素缩放，取整误差不能累积到侧栏目标。
    for step in 0..100 {
        let size = Size::new(1820.0 + step as f32 * 0.8, 772.0);
        layout.update(
            Page::Mapping,
            Message::Resized(Size::new(size.width + BODY_PADDING, size.height)),
        );
        let [left, _, right] = widths(&layout);
        assert_eq!(left, 360.0);
        assert!((right - 480.0).abs() < 1.0);
    }

    let size = Size::new(MIN_BODY_WIDTH + 80.0, 772.0);
    layout.update(
        Page::Mapping,
        Message::Resized(Size::new(size.width + BODY_PADDING, size.height)),
    );
    let [left, main, right] = widths(&layout);
    assert_eq!(main, MIN_MAIN_WIDTH);
    assert!((MIN_LEFT_WIDTH..360.0).contains(&left));
    assert!((MIN_RIGHT_WIDTH..480.0).contains(&right));

    let size = Size::new(MIN_BODY_WIDTH, 672.0);
    layout.update(
        Page::Mapping,
        Message::Resized(Size::new(size.width + BODY_PADDING, size.height)),
    );
    assert_eq!(
        widths(&layout),
        [MIN_LEFT_WIDTH, MIN_MAIN_WIDTH, MIN_RIGHT_WIDTH]
    );

    let size = Size::new(1628.0, 772.0);
    layout.update(
        Page::Mapping,
        Message::Resized(Size::new(size.width + BODY_PADDING, size.height)),
    );
    let main = size.width - MIN_LEFT_WIDTH - MIN_RIGHT_WIDTH;
    assert_eq!(widths(&layout), [MIN_LEFT_WIDTH, main, MIN_RIGHT_WIDTH]);
}
