#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use std::sync::Arc;

use padnorm_i18n::message;

use super::*;
use crate::ui::pages;
use crate::ui::test_helpers::capture_output;
use crate::ui::test_helpers::default_snapshot;
use crate::ui::theme;

#[test]
#[ignore = "需要GPU的多语言页面布局回归"]
fn localized_pages_keep_controls_single_line_at_minimum_width() {
    let palette = crate::ui::theme::Palette::default();
    use iced_controls::interaction::Event;
    use iced_controls::interaction::Shell;
    use iced_controls::interaction::clipboard;
    use iced_controls::interaction::mouse;
    use iced_controls::layout::Point;
    use iced_controls::layout::Rectangle;
    use iced_controls::render::CoreRenderer as _;
    use iced_controls::render::Layout;
    use iced_controls::render::Renderer;
    use iced_controls::render::layout;
    use iced_controls::render::renderer;
    use iced_controls::render::widget;

    #[derive(Default)]
    struct TextBounds(Vec<(String, Rectangle)>, Vec<Rectangle>, Vec<Rectangle>);

    impl widget::Operation for TextBounds {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn widget::Operation)) {
            operate(self);
        }

        fn text(&mut self, _: Option<&widget::Id>, bounds: Rectangle, text: &str) {
            self.0.push((text.to_owned(), bounds));
        }

        fn container(&mut self, _: Option<&widget::Id>, bounds: Rectangle) {
            self.1.push(bounds);
        }

        fn scrollable(
            &mut self,
            _: Option<&widget::Id>,
            bounds: Rectangle,
            _: Rectangle,
            _: iced_controls::layout::Vector,
            _: &mut dyn widget::operation::Scrollable,
        ) {
            self.2.push(bounds);
        }
    }

    use padnorm_core::mapping::gamepad::models;

    fn check<Message>(view: Element<'_, Message>, renderer: &mut Renderer, size: Size) {
        check_device(view, renderer, size, &models::DUALSENSE);
    }

    fn check_device<Message>(
        mut view: Element<'_, Message>,
        renderer: &mut Renderer,
        size: Size,
        device: &models::DeviceDefinition,
    ) {
        let mut tree = widget::Tree::new(&view);
        let node =
            view.as_widget_mut()
                .layout(&mut tree, renderer, &layout::Limits::new(size, size));
        let mut text = TextBounds::default();
        view.as_widget_mut()
            .operate(&mut tree, Layout::new(&node), renderer, &mut text);
        let (heading, bounds) = text.0.first().unwrap();
        if heading == APP_NAME {
            assert!(
                (bounds.center_y() - 24.0).abs() < 1.0,
                "品牌未居中：{bounds:?}"
            );
            let viewport = text.2.first().unwrap();
            for name in [
                message::mapping_title(),
                message::plugin_title(),
                message::other_configuration_title(),
            ] {
                let (_, line) = text.0.iter().find(|(label, _)| label == name).unwrap();
                assert_eq!(line.height, theme::TEXT_LINE_HEIGHT, "导航文字换行：{name}");
            }
            assert_eq!(viewport.y, 48.0);
            assert_eq!(viewport.height, size.height - 96.0);
        } else {
            assert_eq!(bounds.y, 12.0, "面包屑顶部未对齐：{heading}");
        }
        let plugin_headers: Vec<_> = [
            message::plugin_local_library(),
            message::plugin_online_library(),
        ]
        .into_iter()
        .filter_map(|name| text.0.iter().find(|(label, _)| label == name))
        .map(|(_, title)| {
            *text
                .1
                .iter()
                .filter(|bounds| {
                    bounds.width >= size.width - 24.1 && bounds.contains(title.center())
                })
                .min_by(|a, b| a.height.total_cmp(&b.height))
                .unwrap()
        })
        .collect();
        if plugin_headers.len() == 2 {
            let sort_label = format!("· {}", message::plugin_sort_recent());
            let sort_labels: Vec<_> = text
                .0
                .iter()
                .filter(|(label, _)| label == &sort_label)
                .collect();
            assert_eq!(sort_labels.len(), 2);
            assert!(sort_labels.iter().all(|(_, bounds)| bounds.height < 30.0));
            let filters: Vec<_> = text
                .0
                .iter()
                .filter(|(label, _)| label == message::plugin_filter_all())
                .map(|(_, label)| {
                    *text
                        .1
                        .iter()
                        .find(|bounds| bounds.height == 32.0 && bounds.contains(label.center()))
                        .unwrap()
                })
                .collect();
            assert_eq!(filters.len(), 2);
            assert_eq!(plugin_headers[0].height, plugin_headers[1].height);
            for (header, filter) in plugin_headers.iter().zip(&filters) {
                assert!(
                    (filter.y - header.y - header.height - 12.0).abs() < 0.1,
                    "插件库标题与筛选栏间距异常：{header:?} {filter:?}"
                );
            }
            let viewport = text.2.first().unwrap();
            assert!((viewport.y - filters[0].y - filters[0].height - 12.0).abs() < 0.1);
            assert!(plugin_headers[1].y >= viewport.y);
            assert!(plugin_headers[1].y + plugin_headers[1].height <= viewport.y + viewport.height);
        }
        let default_output = padnorm_i18n::display::detail(
            message::other_configuration_default_output(),
            device.default_output.name(),
        );
        let labels = [
            message::ui_reload(),
            message::ui_save_apply(),
            message::ui_defaults(),
            message::ui_add(),
            message::plugin_check_updates(),
            message::plugin_install_file(),
            message::mapping_reset_button(),
            message::mapping_reset_stick(),
            message::mapping_reset_trigger(),
            message::mapping_reset_region(),
            message::ui_button(),
            message::ui_workspace(),
            message::ui_keyboard(),
            message::ui_mouse(),
            message::ui_system(),
            message::plugin_filter_all(),
            message::plugin_filter_enabled(),
            message::plugin_filter_disabled(),
            message::profile_default(),
            message::settings_persistent_mapping(),
            message::settings_restore_mapping(),
            message::settings_interface_language(),
            message::settings_interface_theme(),
            message::settings_default_theme(),
            message::other_configuration_output_mode(),
            default_output.as_str(),
            message::other_configuration_touchpad_split(),
            "DualSense Edge",
            "Xbox 360",
        ];
        if let Some((_, mapping)) = text
            .0
            .iter()
            .find(|(label, _)| label == message::settings_persistent_mapping())
        {
            let repositories = text
                .0
                .iter()
                .find(|(label, _)| label == message::settings_online_repositories())
                .unwrap()
                .1;
            let other = text
                .0
                .iter()
                .find(|(label, _)| label == message::settings_other())
                .unwrap()
                .1;
            assert!(repositories.y < mapping.y && mapping.y < other.y);
            let language_label = text
                .0
                .iter()
                .find(|(label, _)| label == message::settings_interface_language())
                .unwrap()
                .1;
            let theme_label = text
                .0
                .iter()
                .find(|(label, _)| label == message::settings_interface_theme())
                .unwrap()
                .1;
            let language_value = text
                .0
                .iter()
                .find(|(label, _)| label == &padnorm_i18n::language().to_string())
                .unwrap()
                .1;
            let theme_value = text
                .0
                .iter()
                .find(|(label, _)| label == message::settings_default_theme())
                .unwrap()
                .1;
            assert_eq!(language_label.x, theme_label.x);
            assert_eq!(language_value.x, theme_value.x);
            assert_eq!(language_value.width, theme_value.width);
            assert_eq!(language_value.height, theme_value.height);
            for value in [language_value, theme_value] {
                assert!(text.1.iter().any(|bounds| {
                    bounds.width == 200.0
                        && bounds.height == 32.0
                        && bounds.contains(value.center())
                }));
            }
            let language_hint = text
                .0
                .iter()
                .find(|(label, _)| label == message::settings_interface_language_hint())
                .unwrap()
                .1;
            let theme_hint = text
                .0
                .iter()
                .find(|(label, _)| label == message::settings_interface_theme_hint())
                .unwrap()
                .1;
            assert_eq!(
                language_label.union(&language_hint).center_y(),
                language_value.center_y()
            );
            assert_eq!(
                theme_label.union(&theme_hint).center_y(),
                theme_value.center_y()
            );
            assert!(
                !text
                    .0
                    .iter()
                    .any(|(label, _)| label.contains("VID_") || label.contains("\\\\?\\hid"))
            );
        }
        if text.0.iter().any(|(label, bounds)| {
            label == message::other_configuration_title()
                && bounds.height == theme::TITLE_LINE_HEIGHT
        }) {
            let (_, label) = text
                .0
                .iter()
                .find(|(label, _)| label == message::other_configuration_output_mode())
                .expect("其他配置应显示输出模式");
            let (_, hint) = text
                .0
                .iter()
                .find(|(label, _)| label == message::other_configuration_output_mode_hint())
                .expect("输出模式应显示简短说明");
            let (_, value) = text
                .0
                .iter()
                .find(|(label, _)| label == &default_output)
                .expect("输出模式应显示当前选项");
            let select = text
                .1
                .iter()
                .find(|bounds| {
                    bounds.width == 200.0
                        && bounds.height == 32.0
                        && bounds.contains(value.center())
                })
                .expect("输出下拉框应与设置页的 200×32 控件同尺寸");
            let row = text
                .1
                .iter()
                .find(|bounds| {
                    bounds.height == 52.0
                        && bounds.contains(label.center())
                        && bounds.contains(hint.center())
                        && bounds.contains(select.center())
                })
                .expect("输出选项行应与设置页的 52px 行等高");
            assert_eq!(label.height, theme::TEXT_LINE_HEIGHT);
            assert_eq!(hint.height, theme::CAPTION_LINE_HEIGHT);
            assert_eq!(hint.x, label.x);
            assert_eq!(hint.y - label.y - label.height, 4.0);
            assert_eq!(label.union(hint).center_y(), select.center_y());
            let dimensions =
                iced_controls::style::Style::from(theme::Palette::default()).dimensions;
            assert_eq!(
                row.x + row.width,
                size.width - 2.0 * dimensions.panel_scroll_inset - dimensions.scrollbar_width
            );
            assert_eq!(row.x + row.width - select.x - select.width, 8.0);

            let find = |name| {
                text.0
                    .iter()
                    .find(|(label, _)| label == name)
                    .map(|(_, bounds)| bounds)
            };
            let toggles: Vec<_> = text
                .0
                .iter()
                .filter(|(name, _)| name == message::other_configuration_touchpad_split())
                .map(|(_, bounds)| bounds)
                .collect();
            assert_eq!(toggles.len(), device.touchpads.len());
            let trigger = find(message::other_configuration_adaptive_triggers())
                .expect("其他配置应显示自适应扳机分类");
            let mut bottom = row.y + row.height;
            for (index, toggle) in toggles.iter().enumerate() {
                let name = match (toggles.len(), index) {
                    (1, _) => message::gamepad_touchpad(),
                    (_, 0) => message::gamepad_left_touchpad(),
                    _ => message::gamepad_right_touchpad(),
                };
                let touchpad = find(name).expect("每块物理板应有独立的触摸板分类");
                assert!(bottom < touchpad.y && touchpad.y < toggle.y && toggle.y < trigger.y);
                bottom = toggle.y + toggle.height;
            }
        }
        let mut checked = 0;
        for (label, bounds) in text.0 {
            if label == message::ui_add() {
                let width = text
                    .1
                    .iter()
                    .filter(|container| {
                        container.height == 32.0 && container.contains(bounds.center())
                    })
                    .map(|container| container.width)
                    .min_by(f32::total_cmp)
                    .expect("添加按钮应有32px高的容纳框");
                assert!(width >= 100.0, "添加按钮小于100px：{width}");
                if padnorm_i18n::language() == padnorm_core::settings::Language::En {
                    assert_eq!(width, 100.0);
                }
            }
            if labels.contains(&label.as_str()) {
                assert!(
                    bounds.height <= theme::TEXT_LINE_HEIGHT + 0.1,
                    "{:?} {size:?} 控件文字换行：{label} {bounds:?}",
                    padnorm_i18n::language()
                );
                assert!(
                    bounds.x >= 0.0 && bounds.x + bounds.width <= size.width + 0.1,
                    "{:?} {size:?} 控件文字越界：{label} {bounds:?}",
                    padnorm_i18n::language()
                );
                checked += 1;
            }
        }
        assert!(checked > 0);
        let viewport = Rectangle::with_size(size);
        renderer.reset(viewport);
        view.as_widget().draw(
            &tree,
            renderer,
            &Theme::Dark,
            &renderer::Style {
                text_color: crate::ui::theme::Palette::default().text,
            },
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &viewport,
        );
        let physical = Size::new((size.width * 1.5) as u32, (size.height * 1.5) as u32);
        let pixels = renderer::Headless::screenshot(
            renderer,
            physical,
            1.5,
            crate::ui::theme::Palette::default().background,
        );
        assert_eq!(
            pixels.len(),
            physical.width as usize * physical.height as usize * 4
        );
    }

    let runtime = <iced_controls::runtime::executor::Default as iced_controls::runtime::executor::Executor>::new().unwrap();
    let mut renderer = runtime
        .block_on(<Renderer as renderer::Headless>::new(
            theme::Palette::default().font(),
            theme::TEXT_SIZE.into(),
            Some("wgpu"),
        ))
        .expect("多语言页面回归需要可用的GPU");
    // 窗口按钮使用整行高度，正文紧接在导航图标与内外留白之后。
    let bar = titlebar::Titlebar::new(false);
    let view = bar.view(
        palette,
        true,
        Message::ToggleSidebar,
        [None, None],
        Message::Exit,
        Message::Titlebar,
    );
    let mut header: Element<'_, Message> =
        iced_controls::layout::column![view, iced_controls::layout::space().height(Fill)].into();
    let mut tree = widget::Tree::new(&header);
    let size = Size::new(1200.0, 720.0);
    let node =
        header
            .as_widget_mut()
            .layout(&mut tree, &renderer, &layout::Limits::new(size, size));
    assert_eq!(node.children()[0].size().height, 40.0);
    assert_eq!(node.children()[1].bounds().y, 40.0);
    let row = &node.children()[0].children()[0];
    if let Some(buttons) = padnorm_platform::window::caption_buttons(theme::installed_font_family) {
        assert_eq!(row.children().len(), 5);
        let mut actions = Vec::new();
        for (index, button) in row.children()[2..].iter().enumerate() {
            assert_eq!(button.size(), Size::new(buttons.width, 40.0));
            assert_eq!(
                button.bounds().x,
                size.width - (3 - index) as f32 * buttons.width
            );
            // 正文上方的最后一个像素也必须可点击，且不能触发拖窗。
            let cursor = Point::new(
                button.bounds().center_x(),
                node.children()[1].bounds().y - 1.0,
            );
            for event in [
                mouse::Event::ButtonPressed(mouse::Button::Left),
                mouse::Event::ButtonReleased(mouse::Button::Left),
            ] {
                header.as_widget_mut().update(
                    &mut tree,
                    &Event::Mouse(event),
                    Layout::new(&node),
                    mouse::Cursor::Available(cursor),
                    &renderer,
                    &mut clipboard::Null,
                    &mut Shell::new(&mut actions),
                    &Rectangle::with_size(size),
                );
            }
        }
        assert!(
            matches!(
                actions.as_slice(),
                [
                    Message::Titlebar(titlebar::Message::Minimize),
                    Message::Titlebar(titlebar::Message::Maximize),
                    Message::Exit
                ]
            ),
            "{actions:?}"
        );
    } else {
        assert_eq!(row.children().len(), 2);
    }
    let directory =
        std::env::temp_dir().join(format!("padnorm-i18n-layout-{}", std::process::id()));
    let settings =
        padnorm_core::settings::Settings::current_at(&directory.join("settings.yaml")).unwrap();
    let device = padnorm_core::mapping::gamepad::models::find("dualsense").unwrap();
    let snapshot = default_snapshot(&directory, device);
    let output = Output::new(|_| {});
    let mapping = pages::mapping::Page::new(&snapshot, output.clone());
    let profiles = catalog::Catalog::new_test(directory.clone());
    let other_configs = [device, &models::STEAM_CONTROLLER, &models::XBOX_360].map(|device| {
        let snapshot = default_snapshot(&directory, device);
        let (commands, _) = mpsc::channel();
        let mut other_config = pages::main::MainPage::new(
            directory.clone(),
            commands,
            padnorm_platform::wait::Wake::new().unwrap(),
            &settings,
            &GuiSettings::default(),
            Arc::default(),
            &output,
        );
        drop(other_config.select(Some(device), None));
        drop(
            other_config.update(pages::main::Message::Catalog(catalog::Message::Synced(
                device.id,
                0,
                std::time::Instant::now(),
                std::sync::Arc::new(snapshot),
            ))),
        );
        drop(other_config.navigate(pages::main::Page::OtherConfig));
        (device, other_config)
    });
    // 保存后基线即当前快照，视图与初始一致。
    let saved = mapping.clone();
    let mut dirty = mapping.clone();
    drop(dirty.update(
        pages::mapping::Message::Binding(
            padnorm_core::mapping::GamepadButton::South.into(),
            pages::mapping::BindingEdit::Turbo(true),
        ),
        &snapshot,
        &padnorm_core::plugins::Registry::default(),
    ));
    let plugins_directory = directory.join("plugins");
    // 同时覆盖已注册和未能注册的插件条目。
    for (name, manifest) in [
        (
            "GitHub Theme",
            "id: example\nguid: 21bb14f0-e1fd-4ad6-b150-142cc0591ed0\nname: {en: GitHub Theme}\nversion: '0.1.0'\n",
        ),
        ("RC Filter", "name: {en: RC Filter}\n"),
    ] {
        let plugin = plugins_directory.join("online").join(name);
        std::fs::create_dir_all(&plugin).unwrap();
        std::fs::write(plugin.join("manifest.yaml"), manifest).unwrap();
    }
    let registry = Arc::new(padnorm_core::plugins::Registry::load(&plugins_directory).unwrap());
    let (commands, _) = mpsc::channel();
    let sidebar = left::Sidebar::new(
        commands.clone(),
        true,
        padnorm_platform::wait::Wake::new().unwrap(),
    );
    let mut plugins = pages::plugin::Page::new(
        commands,
        padnorm_platform::wait::Wake::new().unwrap(),
        output.clone(),
    );
    drop(plugins.set_registry(registry));
    let catalog = padnorm_core::plugins::repository::Catalog::default();
    let original_language = padnorm_i18n::language();
    for language in [
        padnorm_core::settings::Language::ZhHans,
        padnorm_core::settings::Language::ZhHant,
        padnorm_core::settings::Language::En,
        padnorm_core::settings::Language::Ja,
        padnorm_core::settings::Language::Ko,
        padnorm_core::settings::Language::Fr,
        padnorm_core::settings::Language::De,
    ] {
        padnorm_i18n::set_language(language);
        check(
            sidebar.view(
                palette,
                main::Page::Mapping,
                iced_controls::layout::space().into(),
                |_| (),
            ),
            &mut renderer,
            Size::new(MIN_LEFT_WIDTH, 720.0),
        );
        let mut settings = pages::setting::Page::new(
            directory.clone(),
            Default::default(),
            language,
            true,
            &GuiSettings::default(),
            output.clone(),
        );
        drop(settings.update(pages::setting::Message::MappingsLoaded(
            Default::default(),
            Ok(std::collections::BTreeMap::from([
                ("offline-controller".into(), "DualSense Edge".into()),
                ("another-controller".into(), "Xbox 360".into()),
            ])),
        )));
        for width in [MIN_MAIN_WIDTH, MIN_MAIN_WIDTH + 0.5, 800.0, 900.0] {
            check(
                mapping.view(palette, &snapshot, &profiles, &plugins.button_icons, None),
                &mut renderer,
                Size::new(width, 720.0),
            );
        }
        check(
            saved.view(palette, &snapshot, &profiles, &plugins.button_icons, None),
            &mut renderer,
            Size::new(MIN_MAIN_WIDTH, 720.0),
        );
        check(
            dirty.view(palette, &snapshot, &profiles, &plugins.button_icons, None),
            &mut renderer,
            Size::new(MIN_MAIN_WIDTH, 720.0),
        );
        let merged = Size::new(MIN_MAIN_WIDTH + PANE_SPACING + MIN_RIGHT_WIDTH, 720.0);
        check(
            settings.view(palette, &Default::default(), false, plugins.registry()),
            &mut renderer,
            merged,
        );
        for (model, page) in &other_configs {
            check_device(
                page.view(page.theme().palette()),
                &mut renderer,
                merged,
                model,
            );
        }
        for size in [
            merged,
            Size::new(800.0, 800.0),
            Size::new(900.0, 800.0),
            Size::new(1280.0, 800.0),
        ] {
            check(plugins.view(palette, &catalog, false), &mut renderer, size);
        }
        check(
            mapping.properties(palette, false, plugins.registry(), &plugins.button_icons),
            &mut renderer,
            Size::new(MIN_RIGHT_WIDTH, 720.0),
        );
        use crate::ui::pages::mapping::Selection;
        let mut properties = mapping.clone();
        for selection in [
            Selection::LeftStick,
            Selection::Button(padnorm_core::mapping::GamepadButton::LeftTrigger),
            Selection::Touchpad(
                padnorm_core::mapping::TouchpadId::First
                    .region(padnorm_core::mapping::TouchpadSide::Whole),
            ),
        ] {
            drop(properties.update(
                pages::mapping::Message::Select(selection),
                &snapshot,
                plugins.registry(),
            ));
            check(
                properties.properties(palette, false, plugins.registry(), &plugins.button_icons),
                &mut renderer,
                Size::new(MIN_RIGHT_WIDTH, 720.0),
            );
        }
    }
    padnorm_i18n::set_language(original_language);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn resizing_preserves_other_sidebar_and_minimum_widths() {
    let mut panels = Panels::new(WindowLayout::default());
    let initial = Size::new(
        Panels::window_size(WindowLayout::default()).width - BODY_PADDING,
        672.0,
    );
    assert_eq!(panels.widths(initial), [256.0, 680.0, 440.0]);

    for size in [
        initial,
        Size::new(MIN_PANELS_WIDTH, 672.0),
        Size::new(MIN_PANELS_WIDTH + 0.25, 672.0),
        Size::new(MIN_PANELS_WIDTH + 0.5, 672.0),
        Size::new(MIN_PANELS_WIDTH + 0.75, 672.0),
        Size::new(2384.0, 1032.0),
    ] {
        panels.constrain(size);
        for (split, unchanged) in [(panels.left_split.unwrap(), 2), (panels.right_split, 0)] {
            for ratio in [0.3, 1.0, 0.0, 0.6] {
                let before = panels.widths(size);
                panels.resize(pane_grid::ResizeEvent { split, ratio }, size);
                let after = panels.widths(size);
                assert_eq!(after[unchanged], before[unchanged], "{size:?} at {ratio}");
                assert!(panels.sidebar_widths[0] >= MIN_LEFT_WIDTH);
                assert!(panels.sidebar_widths[1] >= MIN_RIGHT_WIDTH);
                // 几何尺寸沿用Iced原生取整，三栏使用同一检查规则。
                assert!(
                    after
                        .iter()
                        .zip([MIN_LEFT_WIDTH, MIN_MAIN_WIDTH, MIN_RIGHT_WIDTH])
                        .all(|(width, minimum)| width.round() >= minimum)
                );
                assert_eq!(after.iter().sum::<f32>() + 2.0 * PANE_SPACING, size.width);
                let two_panel_regions = panels.merged.layout().pane_regions(
                    PANE_SPACING,
                    MIN_LEFT_WIDTH.min(MIN_RIGHT_WIDTH),
                    size,
                );
                for (pane, panel) in panels.merged.iter() {
                    assert_eq!(
                        two_panel_regions[pane].width,
                        match panel {
                            Panel::Left => after[0],
                            Panel::Main => after[1] + after[2] + PANE_SPACING,
                            Panel::Right => unreachable!("两栏布局不含独立属性栏"),
                        }
                    );
                }
            }
        }
    }
}

#[test]
fn shrinking_window_preserves_minimum_content_width() {
    let large = Size::new(2384.0, 1032.0);
    for left in [280.0, 900.0, 1320.0] {
        let mut panels = Panels::new(WindowLayout::default());
        panels.set_widths(
            left,
            large.width - left - MIN_MAIN_WIDTH - 2.0 * PANE_SPACING,
            large.width,
        );
        for size in [
            Size::new(MIN_PANELS_WIDTH, 672.0),
            Size::new(MIN_PANELS_WIDTH + 0.25, 672.0),
            Size::new(MIN_PANELS_WIDTH + 0.5, 672.0),
            Size::new(MIN_PANELS_WIDTH + 0.75, 672.0),
            Size::new(1493.5, 672.0),
            large,
        ] {
            panels.constrain(size);
            let widths = panels.widths(size);
            assert!(panels.sidebar_widths[0] >= MIN_LEFT_WIDTH);
            assert!(panels.sidebar_widths[1] >= MIN_RIGHT_WIDTH);
            assert!(
                widths
                    .iter()
                    .zip([MIN_LEFT_WIDTH, MIN_MAIN_WIDTH, MIN_RIGHT_WIDTH])
                    .all(|(width, minimum)| width.round() >= minimum)
            );
            assert_eq!(widths.iter().sum::<f32>() + 2.0 * PANE_SPACING, size.width);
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
    let size = Panels::window_size(window);
    assert_eq!(size, Size::new(1776.5, window.height));
    let body = Size::new(size.width - BODY_PADDING, 832.0);
    let panels = Panels::new(window);
    assert_eq!(panels.widths(body), [310.0, 950.0, 500.5]);

    let small = WindowLayout {
        left_width: -1.0,
        main_width: 0.0,
        right_width: MIN_RIGHT_WIDTH - 1.0,
        height: 1.0,
    };
    let size = Panels::window_size(small);
    assert_eq!(size, MIN_WINDOW_SIZE);
    let panels = Panels::new(small);
    assert_eq!(
        panels.widths(Size::new(size.width - BODY_PADDING, 672.0)),
        [MIN_LEFT_WIDTH, MIN_MAIN_WIDTH, MIN_RIGHT_WIDTH]
    );
}

#[test]
fn window_resizing_changes_main_before_shrinking_sidebars() {
    let mut panels = Panels::new(WindowLayout {
        left_width: 360.0,
        main_width: 1164.0,
        right_width: 480.0,
        height: 820.0,
    });
    for width in [2020.0, 1820.0] {
        let size = Size::new(width, 772.0);
        panels.constrain(size);
        let [left, main, right] = panels.widths(size);
        assert_eq!([left, right], [360.0, 480.0]);
        assert_eq!(main, width - left - right - 2.0 * PANE_SPACING);
    }
    // 125% DPI下逐个物理像素缩放，取整误差不能累积到侧栏目标。
    for step in 0..100 {
        let size = Size::new(1820.0 + step as f32 * 0.8, 772.0);
        panels.constrain(size);
        let [left, _, right] = panels.widths(size);
        assert_eq!(left, 360.0);
        assert!((right - 480.0).abs() < 1.0);
    }

    let size = Size::new(MIN_PANELS_WIDTH + 80.0, 772.0);
    panels.constrain(size);
    let [left, main, right] = panels.widths(size);
    assert_eq!(main, MIN_MAIN_WIDTH);
    assert!((MIN_LEFT_WIDTH..360.0).contains(&left));
    assert!((MIN_RIGHT_WIDTH..480.0).contains(&right));

    let size = Size::new(MIN_PANELS_WIDTH, 672.0);
    panels.constrain(size);
    assert_eq!(
        panels.widths(size),
        [MIN_LEFT_WIDTH, MIN_MAIN_WIDTH, MIN_RIGHT_WIDTH]
    );

    let size = Size::new(1628.0, 772.0);
    panels.constrain(size);
    assert_eq!(
        panels.widths(size),
        [MIN_LEFT_WIDTH, 1060.0, MIN_RIGHT_WIDTH]
    );
}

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
    let display = crate::ui::display::Display::new();
    let (errors, _) = mpsc::channel();
    let wake = padnorm_platform::wait::Wake::new().unwrap();
    Window {
        output: display.output.clone(),
        closing: false,
        titlebar: titlebar::Titlebar::new(false),
        theme_change: None,
        left_sidebar: left::Sidebar::new(commands.clone(), debug, wake.clone()),
        main_page: main::MainPage::new(
            directory.clone(),
            commands,
            wake,
            &settings,
            &gui,
            Arc::default(),
            &display.output,
        ),
        screen: display.screen,
        panels: Panels::new(gui.window),
        panels_size: Size::new(800.0, 600.0),
        height: 600.0,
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
    drop(window.update(Message::PanelsSizeChanged(size), ready));
    let widths = window.panels.widths(size);
    let go = |page| Message::LeftSidebar(left::Message::Navigate(page));
    drop(window.update(go(main::Page::OtherConfig), ready));
    drop(window.update(go(main::Page::OtherConfig), ready));
    drop(window.update(Message::ToggleSidebar, ready));
    assert_eq!(window.panels.merged.iter().count(), 1);
    assert_eq!(window.panels.state.iter().count(), 2);
    assert_eq!(window.panels.widths(size), widths);
    drop(window.update(Message::MainPage(main::Message::Back), ready));
    assert_eq!(window.main_page.active, main::Page::Mapping);
    assert!(matches!(
        window.main_page.history(),
        [None, Some(main::Message::Forward)]
    ));
    drop(window.update(Message::MainPage(main::Message::Forward), ready));
    assert_eq!(window.main_page.active, main::Page::OtherConfig);
    drop(window.update(Message::ToggleSidebar, ready));
    assert_eq!(window.panels.widths(size), widths);
    drop(window.update(Message::MainPage(main::Message::Back), ready));
    drop(window.update(go(main::Page::Setting), ready));
    assert!(window.main_page.history()[1].is_none());
    std::fs::remove_dir_all(&window.directory).unwrap();
}

#[test]
fn only_switching_themes_starts_a_reveal() {
    use pages::setting::Message as Setting;

    let mut window = test_window(false);
    let ready = || std::future::ready(());
    let setting = |message| Message::MainPage(main::Message::Setting(message));
    let selection = padnorm_core::plugins::PluginItemRef {
        plugin: "4d6a812c-2fc9-48e5-9084-7288db269218".into(),
        id: "violet".into(),
    };
    let previous = window.visible_palette();
    let mut theme = padnorm_theme::Theme::default();
    theme.blue = theme.warning;
    drop(window.main_page.load_theme());
    drop(window.update(
        setting(Setting::loaded_theme(1, selection.clone(), theme)),
        ready,
    ));
    assert_eq!(window.visible_palette(), previous);
    assert!(matches!(
        window.theme_change,
        Some(ThemeChange::Capturing(_))
    ));
    let generation = window.main_page.theme().generation();
    let refresh = || setting(Setting::RefreshTheme(generation));
    let result = |request, theme| setting(Setting::ThemeRefreshed(request, Ok(Box::new(theme))));

    // 截图尚未返回时收到连续通知，只追加一次求值，原截图仍能结束这次切换。
    assert!(window.update(refresh(), ready).units() > 0);
    for _ in 0..3 {
        assert_eq!(window.update(refresh(), ready).units(), 0);
    }
    theme.radii.control = 12.0;
    theme.motion.toggle_duration_ms = 35;
    theme.text = theme.danger;
    assert!(window.update(result(2, theme), ready).units() > 0);
    drop(window.update(Message::ThemeFrame(generation, None), ready));
    let current = window.visible_palette();
    assert_eq!(current.radii, theme.radii);
    assert_eq!(current.motion, theme.motion);
    assert_eq!(current.text, previous.danger);
    assert_eq!(window.update(result(3, theme), ready).units(), 0);
    assert_eq!(window.visible_palette().revision(), current.revision());

    theme.motion.popup_duration_ms = 0;
    drop(window.update(refresh(), ready));
    drop(window.update(result(4, theme), ready));
    assert_eq!(window.visible_palette().motion, theme.motion);
    assert!(window.theme_change.is_none());
    drop(window.main_page.load_theme());
    theme.background = theme.panel;
    drop(window.update(setting(Setting::loaded_theme(5, selection, theme)), ready));
    assert_eq!(window.visible_palette().background, previous.panel);
    assert_eq!(window.main_page.theme().generation(), generation);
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

/// 界面调试配置的变更同步侧栏与主页面选区，避免左右指向不同设备。
#[test]
fn gui_debug_change_syncs_sidebar_and_main_page_selection() {
    let mut window = test_window(true);
    // 初始 debug 开启：侧栏预选首个型号预览，主页面同步选中。
    let preview = window.left_sidebar.selected_model();
    assert!(preview.is_some());
    drop(window.main_page.select(preview, None));
    assert_eq!(window.main_page.selected(), preview.map(|model| model.id));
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
                drop(window.update(invalid, ready));
                assert_eq!(window.left_sidebar.selected_model(), preview);

                drop(window.update(
                    Message::LeftSidebar(left::Message::Select(left::Selection::Preview(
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
                assert!(window.left_sidebar.selected_model().is_none());
                assert_eq!(window.title(), "PadNorm");
                assert_eq!(
                    window.main_page.selected(),
                    window.left_sidebar.selected_model().map(|model| model.id)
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
    assert_eq!(
        GuiSettings::load_at(&gui_path).unwrap(),
        GuiSettings::default()
    );
    assert_eq!(fs_kit::read_text(&core_path).unwrap(), old_core);

    let gui = GuiSettings::parse_at(
        &gui_path,
        "theme: {plugin: colors, id: dark}\nfont: Example\nwindow: {height: 900}\n",
    )
    .unwrap();
    assert_eq!(gui.theme, None);
    assert_eq!(gui.font.as_deref(), Some("Example"));
    assert_eq!(gui.window.height, 900.0);

    let invalid = "window:\n  height: -1\n";
    std::fs::write(&gui_path, invalid).unwrap();
    assert!(GuiSettings::load_at(&gui_path).is_err());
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
        left_width: -1.0,
        main_width: 0.0,
        right_width: MIN_RIGHT_WIDTH - 1.0,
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
            left_width: MIN_LEFT_WIDTH,
            main_width: MIN_MAIN_WIDTH,
            right_width: MIN_RIGHT_WIDTH,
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
