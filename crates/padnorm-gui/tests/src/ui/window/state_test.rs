#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use std::sync::Arc;

use iced_controls::layout::Size;
use iced_controls::runtime::futures::StreamExt;

use super::layout::MIN_LEFT_WIDTH;
use super::layout::MIN_MAIN_WIDTH;
use super::layout::MIN_RIGHT_WIDTH;
use super::*;
use crate::ui::app::configuration::PageLayout;
use crate::ui::app::theme;
use crate::ui::test_helpers::capture_output;

fn test_window(debug: bool) -> Window {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory =
        std::env::temp_dir().join(format!("padnorm-window-{}-{unique}", std::process::id()));
    let settings =
        padnorm_core::settings::Settings::current_at(&directory.join("settings.yaml")).unwrap();
    let gui_path = GuiSettings::path_in(&directory);
    let gui = GuiSettings::update_at(&gui_path, |settings| {
        settings.debug = debug;
        Ok(())
    })
    .unwrap();
    let (commands, _commands_rx) = std::sync::mpsc::channel();
    let display = crate::ui::app::Display::new();
    let (errors, _) = mpsc::channel();
    let wake = padnorm_platform::wait::Wake::new().unwrap();
    Window {
        output: display.output.clone(),
        wake: wake.clone(),
        closing: false,
        titlebar: titlebar::Titlebar::new(false),
        theme_change: None,
        sidebar: sidebar::Sidebar::new(commands.clone(), debug, wake.clone()),
        pages: pages::Pages::new(
            directory.clone(),
            commands,
            wake,
            &settings,
            &gui,
            Arc::default(),
            &display.output,
        ),
        screen: display.screen,
        layout: Layout::new(gui.window),
        directory,
        gui_config: Ok(gui),
        errors,
    }
}

#[test]
fn sidebar_visibility_preserves_widths_and_page_history() {
    let mut window = test_window(true);
    let ready = || std::future::ready(());
    let size = Size::new(1384.0, 720.0);
    drop(window.update(Message::Layout(layout::Message::Resized(size)), ready));
    let widths = window.layout.saved();
    let go = Message::Navigate;
    drop(window.update(go(pages::Page::OtherConfig), ready));
    drop(window.update(go(pages::Page::OtherConfig), ready));
    drop(window.update(Message::ToggleSidebar, ready));
    assert!(!window.layout.sidebar_visible());
    assert_eq!(window.layout.saved(), widths);
    drop(window.update(Message::Pages(pages::Message::Back), ready));
    assert_eq!(window.pages.active, pages::Page::Mapping);
    assert!(matches!(
        window.pages.history(),
        [None, Some(pages::Message::Forward)]
    ));
    drop(window.update(Message::Pages(pages::Message::Forward), ready));
    assert_eq!(window.pages.active, pages::Page::OtherConfig);
    drop(window.update(Message::ToggleSidebar, ready));
    assert!(window.layout.sidebar_visible());
    assert_eq!(window.layout.saved(), widths);
    drop(window.update(Message::Pages(pages::Message::Back), ready));
    drop(window.update(go(pages::Page::Setting), ready));
    assert!(window.pages.history()[1].is_none());
    std::fs::remove_dir_all(&window.directory).unwrap();
}

#[test]
fn only_switching_themes_starts_a_reveal() {
    use pages::setting::Message as Setting;

    let mut window = test_window(false);
    let ready = || std::future::ready(());
    let setting = |message| Message::Pages(pages::Message::Setting(message));
    let selection = padnorm_core::plugins::PluginItemRef {
        plugin: "4d6a812c-2fc9-48e5-9084-7288db269218".into(),
        id: "violet".into(),
    };
    let previous = window.visible_palette();
    let mut theme = padnorm_theme::Theme::default();
    theme.accent = theme.warning;
    drop(window.pages.load_theme());
    drop(window.update(
        setting(Setting::loaded_theme(1, selection.clone(), theme)),
        ready,
    ));
    assert_eq!(window.visible_palette(), previous);
    assert!(matches!(
        window.theme_change,
        Some(ThemeChange::Capturing(_))
    ));
    let generation = window.pages.theme().generation();
    let refresh = || setting(Setting::RefreshTheme(generation));
    let result = |request, theme| setting(Setting::ThemeRefreshed(request, Ok(Box::new(theme))));

    // 截图尚未返回时收到连续通知，只追加一次求值，原截图仍能结束这次切换。
    assert!(window.update(refresh(), ready).units() > 0);
    for _ in 0..3 {
        assert_eq!(window.update(refresh(), ready).units(), 0);
    }
    theme.radii.control = 12.0;
    theme.motion.toggle_duration_ms = 35;
    theme.foreground_secondary = theme.danger;
    assert!(window.update(result(2, theme), ready).units() > 0);
    drop(window.update(Message::ThemeFrame(generation, None), ready));
    let current = window.visible_palette();
    assert_eq!(current.radii, theme.radii);
    assert_eq!(current.motion, theme.motion);
    assert_eq!(current.foreground_secondary, previous.danger);
    assert_eq!(window.update(result(3, theme), ready).units(), 0);
    assert_eq!(window.visible_palette().revision(), current.revision());

    theme.motion.popup_duration_ms = 0;
    drop(window.update(refresh(), ready));
    drop(window.update(result(4, theme), ready));
    assert_eq!(window.visible_palette().motion, theme.motion);
    assert!(window.theme_change.is_none());
    drop(window.pages.load_theme());
    theme.background = theme.panel;
    drop(window.update(setting(Setting::loaded_theme(5, selection, theme)), ready));
    assert_eq!(window.visible_palette().background, previous.panel);
    assert_eq!(window.pages.theme().generation(), generation);
    assert!(window.theme_change.is_none());
    std::fs::remove_dir_all(&window.directory).unwrap();
}

#[test]
fn first_window_uses_the_resolved_palette() {
    let id = window::Id::unique();
    let palette = theme::Palette::default();
    let mut custom = palette;
    custom.background = palette.panel;

    let mut default = titlebar::Titlebar::new(false);
    assert!(
        default
            .update(palette, titlebar::Message::Opened(id))
            .unwrap()
            .units()
            > 0
    );

    let mut window_first = titlebar::Titlebar::new(true);
    assert_eq!(
        window_first
            .update(palette, titlebar::Message::Opened(id))
            .unwrap()
            .units(),
        0
    );
    assert_eq!(window_first.update_theme(palette, true, false).units(), 0);
    assert!(window_first.update_theme(custom, false, true).units() > 0);
    assert_eq!(window_first.update_theme(custom, false, false).units(), 0);

    let mut theme_first = titlebar::Titlebar::new(true);
    assert_eq!(theme_first.update_theme(custom, false, true).units(), 0);
    assert!(
        theme_first
            .update(custom, titlebar::Message::Opened(id))
            .unwrap()
            .units()
            > 0
    );
}

#[test]
fn startup_reveals_only_after_the_prepared_layout_is_redrawn() {
    let id = window::Id::unique();
    let palette = theme::Palette::default();
    let mut titlebar = titlebar::Titlebar::new(false);
    assert_eq!(
        titlebar
            .update(palette, titlebar::Message::Redrawn)
            .unwrap()
            .units(),
        0,
    );
    assert_eq!(
        titlebar
            .update(palette, titlebar::Message::Prepared(id, false))
            .unwrap()
            .units(),
        0,
    );
    assert!(
        titlebar
            .update(palette, titlebar::Message::Redrawn)
            .unwrap()
            .units()
            > 0
    );
    assert_eq!(
        titlebar
            .update(palette, titlebar::Message::Redrawn)
            .unwrap()
            .units(),
        0,
    );
}

fn assert_gui_backup(directory: &Path, original: &[u8]) {
    assert!(std::fs::read_dir(directory).unwrap().any(|entry| {
        let path = entry.unwrap().path();
        path.extension().is_some_and(|ext| ext == "bac")
            && fs_kit::read_bytes(&path).unwrap() == original
    }));
}

/// 界面调试配置的变更同步侧栏与主页面选区，避免左右指向不同设备。
#[test]
fn gui_debug_change_syncs_sidebar_and_pages_selection() {
    let mut window = test_window(true);
    // 初始 debug 开启：侧栏预选首个型号预览，主页面同步选中。
    let preview = window.sidebar.selected_model();
    assert!(preview.is_some());
    window.pages.select(window.sidebar.selected_input());
    assert_eq!(window.pages.selected(), preview.map(|model| model.id));
    assert_eq!(window.title(), "DualShock 4 - PadNorm");

    let path = GuiSettings::path_in(&window.directory);
    let directory = window.directory.clone();
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
        .block_on(async {
            tokio::time::timeout(Duration::from_secs(5), async {
                let mut changes = std::pin::pin!(gui_config_messages(&directory));
                let ready = || std::future::ready(());
                let initial = changes.next().await.unwrap();
                assert!(matches!(&initial, Message::GuiConfig(Ok(config)) if config.debug));
                assert_eq!(window.update(initial, ready).units(), 0);

                fs_kit::save_stream(&path, &[0xff][..]).unwrap();
                let invalid = changes.next().await.unwrap();
                assert!(matches!(&invalid, Message::GuiConfig(Err(_))));
                assert_gui_backup(&directory, &[0xff]);
                drop(window.update(invalid, ready));
                assert_eq!(window.sidebar.selected_model(), preview);

                drop(window.update(
                    Message::Sidebar(sidebar::Message::Select(sidebar::Selection::Preview(
                        "xbox_360",
                    ))),
                    ready,
                ));
                assert_eq!(window.title(), "Xbox 360 - PadNorm");

                // 外部关闭 debug 后，侧栏和主页面必须同步清除预览选区。
                fs_kit::save_file(&path, "debug: false\n", fs_kit::WriteMode::Overwrite).unwrap();
                let updated = changes.next().await.unwrap();
                assert!(matches!(&updated, Message::GuiConfig(Ok(config)) if !config.debug));
                drop(window.update(updated, ready));
                assert!(window.sidebar.selected_model().is_none());
                assert_eq!(window.title(), "PadNorm");
                assert_eq!(
                    window.pages.selected(),
                    window.sidebar.selected_model().map(|model| model.id)
                );
            })
            .await
            .unwrap();
        });
    assert!(!window.closing);
    std::fs::remove_dir_all(&window.directory).unwrap();
}

#[test]
fn gui_config_initializes_independently_and_keeps_invalid_edits() {
    let window = test_window(false);
    let gui_path = GuiSettings::path_in(&window.directory);
    let core_path = window.directory.join("settings.yaml");
    let old_core = "debug: true\ntheme: broken\nwindow:\n  height: 1440\n";
    std::fs::write(&core_path, old_core).unwrap();
    std::fs::remove_file(&gui_path).unwrap();
    assert!(GuiSettings::read_at(&gui_path).is_err());
    assert!(GuiSettings::from_bytes(&gui_path, None).is_err());
    assert!(!gui_path.exists());
    assert_eq!(
        GuiSettings::load_at(&gui_path).unwrap(),
        GuiSettings::default()
    );
    assert_eq!(fs_kit::read_text(&core_path).unwrap(), old_core);

    let broken = "theme: {plugin: colors, id: dark}\nfont: Example\nwindow: {height: 900}\n";
    std::fs::write(&gui_path, broken).unwrap();
    let gui = GuiSettings::load_at(&gui_path).unwrap();
    assert_eq!(gui.theme, None);
    assert_eq!(gui.font.as_deref(), Some("Example"));
    assert_eq!(gui.window.height, 900.0);
    assert_gui_backup(&window.directory, broken.as_bytes());
    let saved = fs_kit::read_text(&gui_path).unwrap();
    assert_ne!(saved, broken);
    assert_eq!(GuiSettings::read_at(&gui_path).unwrap(), gui);
    assert!(
        GuiSettings::update_at(&gui_path, |settings| {
            settings.window.plugin.main_width = f32::NAN;
            Ok(())
        })
        .is_err()
    );
    assert_eq!(fs_kit::read_text(&gui_path).unwrap(), saved);

    let invalid = "window:\n  height: -1\n";
    std::fs::write(&gui_path, invalid).unwrap();
    assert!(GuiSettings::load_at(&gui_path).is_err());
    assert_gui_backup(&window.directory, invalid.as_bytes());
    assert_eq!(fs_kit::read_text(&gui_path).unwrap(), invalid);
    std::fs::remove_dir_all(&window.directory).unwrap();
}

#[test]
fn exit_saves_minimum_widths_and_reports_layout_write_failure() {
    let window = test_window(false);
    let gui_path = GuiSettings::path_in(&window.directory);
    let (output, events) = capture_output();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let core_path = window.directory.join("settings.yaml");
    let old_core = fs_kit::read_text(&core_path).unwrap();
    let theme = padnorm_core::plugins::PluginItemRef {
        plugin: "550e8400-e29b-41d4-a716-446655440000".into(),
        id: "theme".into(),
    };
    GuiSettings::update_at(&gui_path, |settings| {
        settings.debug = true;
        settings.theme = Some(theme.clone());
        Ok(())
    })
    .unwrap();
    let narrow = WindowLayout {
        width: 0.0,
        sidebar_width: -1.0,
        mapping: PageLayout {
            main_width: 0.0,
            properties_width: MIN_RIGHT_WIDTH - 1.0,
        },
        plugin: PageLayout {
            main_width: 304.0,
            properties_width: 480.0,
        },
        height: 880.0,
    };
    let save = || runtime.block_on(save_window_layout(gui_path.clone(), narrow, output.clone()));
    save();
    assert!(events.try_recv().is_err());
    let saved = GuiSettings::read_at(&gui_path).unwrap();
    assert!(saved.debug);
    assert_eq!(saved.theme, Some(theme));
    assert_eq!(fs_kit::read_text(&core_path).unwrap(), old_core);
    assert_eq!(
        saved.window,
        WindowLayout {
            width: MIN_WINDOW_SIZE.width,
            sidebar_width: MIN_LEFT_WIDTH,
            mapping: PageLayout {
                main_width: MIN_MAIN_WIDTH,
                properties_width: MIN_RIGHT_WIDTH,
            },
            plugin: narrow.plugin,
            height: narrow.height,
        }
    );
    // 以同名目录阻断 gui.yaml 的读取和写入。
    std::fs::remove_file(&gui_path).unwrap();
    std::fs::create_dir(&gui_path).unwrap();
    let error = GuiSettings::update_at(&gui_path, |_| Ok(())).unwrap_err();
    save();
    let Event::Notification(notice) = events.try_recv().unwrap() else {
        panic!("需要收到窗口布局写入失败通知");
    };
    assert_eq!(
        notice.category,
        padnorm_core::integrations::output::Category::App
    );
    assert_eq!(
        notice.message,
        padnorm_message::message::err_ui_save_layout(&padnorm_core::integrations::errors::to_text(
            &error
        )),
    );
    assert!(events.try_recv().is_err());

    std::fs::remove_dir_all(&window.directory).unwrap();
}
