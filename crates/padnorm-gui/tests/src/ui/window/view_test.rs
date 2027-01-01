use std::sync::Arc;
use std::sync::mpsc;

use iced_controls::layout::Fill;
use iced_controls::layout::Size;
use iced_controls::style::Theme;
use padnorm_core::integrations::output::Output;
use padnorm_core::plugins::repository;
use padnorm_i18n::display::APP_NAME;
use padnorm_i18n::message;

use super::*;
use crate::ui::app::configuration::GuiSettings;
use crate::ui::app::configuration::WindowLayout;
use crate::ui::app::theme;
use crate::ui::pages;
use crate::ui::pages::mapping;
use crate::ui::pages::mapping::Selection;
use crate::ui::test_helpers::default_snapshot;
use crate::ui::titlebar;
use crate::ui::window::layout::MIN_LEFT_WIDTH;
use crate::ui::window::layout::MIN_MAIN_WIDTH;
use crate::ui::window::layout::MIN_RIGHT_WIDTH;
use crate::ui::window::sidebar;

#[expect(clippy::disallowed_methods, reason = "测试直接构造插件清单和配置目录")]
#[test]
#[ignore = "需要GPU的多语言页面布局回归"]
fn localized_pages_keep_controls_single_line_at_minimum_width() {
    let palette = theme::Palette::default();
    use iced_controls::interaction::Event;
    use iced_controls::interaction::Shell;
    use iced_controls::interaction::clipboard;
    use iced_controls::interaction::mouse;
    use iced_controls::layout::Point;
    use iced_controls::layout::Rectangle;
    use iced_controls::render::CoreRenderer as _;
    use iced_controls::render::Layout;
    use iced_controls::render::Renderer;
    use iced_controls::render::layout::Limits;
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

    fn check(
        mut view: Element<'_, ()>,
        renderer: &mut Renderer,
        size: Size,
        device: &models::DeviceDefinition,
        page: Option<pages::Page>,
    ) {
        let mut tree = widget::Tree::new(&view);
        let node = view
            .as_widget_mut()
            .layout(&mut tree, renderer, &Limits::new(size, size));
        let mut text = TextBounds::default();
        view.as_widget_mut()
            .operate(&mut tree, Layout::new(&node), renderer, &mut text);
        let (heading, bounds) = text.0.first().unwrap();
        let expected = match page {
            None => APP_NAME,
            Some(pages::Page::Mapping | pages::Page::OtherConfig) => message::profile_default(),
            Some(pages::Page::Plugin) => message::plugin_title(),
            Some(pages::Page::Setting) => message::settings_title(),
        };
        assert_eq!(heading, expected);
        // 侧栏、设置和其他配置的折叠标题都由文本行高与共用内距撑开。
        let dim = iced_controls::style::Style::from(theme::Palette::default()).dimensions;
        let section_header = |name: &str, margin: f32| {
            let (_, title) = text.0.iter().find(|(label, _)| label == name).unwrap();
            let mut bounds = title.expand(dim.section_padding);
            bounds.width = size.width - 2.0 * margin;
            assert_eq!(bounds.x, margin);
            assert!(text.1.contains(&bounds), "{name}: {bounds:?}");
            bounds
        };
        if page.is_none() {
            section_header(message::ui_workspace(), dim.list_padding);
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
                assert_eq!(line.height, padnorm_theme::TEXT_SIZE, "导航文字换行：{name}");
            }
            assert_eq!(viewport.y, 48.0);
            assert_eq!(viewport.height, size.height - 48.0 - 56.0);
            let settings = Layout::new(&node).child(2).child(0).bounds();
            assert_eq!(settings.x, 16.0);
            assert_eq!(settings.width, size.width - 32.0);
            assert_eq!(settings.height, 32.0);
            assert_eq!(settings.y + settings.height, size.height - 8.0);
        } else {
            let action = message::ui_reload();
            let (_, action) = text.0.iter().find(|(label, _)| label == action).unwrap();
            assert_eq!(
                bounds.center_y(),
                action.center_y(),
                "页头未和操作按钮对齐：{heading}"
            );
            if heading == message::profile_default() {
                assert_eq!(
                    text.0.iter().filter(|(label, _)| label == heading).count(),
                    1
                );
            }
        }
        if page == Some(pages::Page::Mapping) {
            // 标题和保存操作贯穿整个工作区，层选择器只占用手柄图一侧。
            let resets = [
                message::mapping_reset_button(),
                message::mapping_reset_stick(),
                message::mapping_reset_trigger(),
                message::mapping_reset_region(),
            ];
            let (_, reset) = text
                .0
                .iter()
                .find(|(name, _)| resets.contains(&name.as_str()))
                .unwrap();
            let (_, save) = text
                .0
                .iter()
                .find(|(name, _)| name == message::ui_save_apply())
                .unwrap();
            assert!(save.center_x() > reset.x);
            assert_eq!(bounds.x, 16.0);
            assert_eq!(bounds.center_y(), 24.0);
            let properties = text
                .2
                .iter()
                .find(|area| area.x <= reset.center_x() && reset.center_x() < area.x + area.width)
                .unwrap();
            assert_eq!(properties.width, MIN_RIGHT_WIDTH);
            assert_eq!(properties.y, 48.0 + 6.0);
            assert!(text.1.iter().any(|area| {
                area.x == properties.x + 16.0
                    && area.width == properties.width - 32.0
                    && area.height == 32.0
                    && area.contains(reset.center())
            }));
            // 重置图标和文字整组居中，图标宽 16，间距 8。
            let center = reset.center_x() - (16.0 + 8.0) / 2.0;
            assert!((center - properties.center_x()).abs() < 0.001);
            assert_eq!(reset.center_y(), size.height - 16.0 - 16.0);
            assert_eq!(
                properties.y + properties.height,
                size.height - 16.0 - 32.0 - 16.0
            );
            let mut label_x = 16.0 + 8.0;
            for layer in 0..padnorm_core::mapping::SystemButton::ALL.len() {
                let label = message::mapping_layer(&layer);
                let (_, tab) = text.0.iter().find(|(name, _)| name == &label).unwrap();
                assert_eq!(tab.center_y(), 48.0 + 16.0 + 16.0);
                assert!((tab.x - label_x).abs() < 0.1, "{label}: {tab:?}");
                label_x += tab.width + 8.0 + 12.0 + 8.0;
            }
        }
        if page == Some(pages::Page::Setting) && size.width == 1016.0 {
            assert!(
                text.1
                    .iter()
                    .any(|area| area.width == 384.0 && area.height == 32.0 && area.y == 8.0)
            );
        }
        if page == Some(pages::Page::Plugin) {
            let find = |name: &str| {
                let mut matches = text.0.iter().filter(|(label, _)| label == name);
                let bounds = matches
                    .next()
                    .unwrap_or_else(|| panic!("插件页缺少 {name}"))
                    .1;
                assert!(matches.next().is_none(), "插件页重复显示 {name}");
                bounds
            };
            let local = find(message::plugin_local_library());
            let online = find(message::plugin_online_library());
            assert_eq!(local.x, 16.0 + 8.0);
            assert_eq!(local.x, online.x);
            let viewport = text
                .2
                .iter()
                .find(|area| area.contains(local.center()))
                .unwrap();
            assert_eq!(viewport.y, 48.0 + 16.0 + 32.0);
            assert_eq!(local.center_y(), viewport.y + 4.0 + 16.0);
            if size.width == 1016.0 {
                assert_eq!(viewport.width, 296.0);
            }
            // 搜索框中的筛选和分组操作都在最右侧，点击区 24×24，外侧留 4。
            for y in [48.0 + 16.0 + 16.0, local.center_y(), online.center_y()] {
                assert!(
                    text.1.iter().any(|area| {
                        area.x == viewport.width - 16.0 - 4.0 - 24.0
                            && area.center_y() == y
                            && area.size() == Size::new(24.0, 24.0)
                    }),
                    "插件列表操作未对齐 {y} {viewport:?}"
                );
            }
            assert!(text.1.iter().any(|area| {
                area.x == 16.0 && area.width == viewport.width - 32.0 && area.height == 56.0
            }));
            let title = text
                .0
                .iter()
                .find(|(name, line)| name == "GitHub Theme" && line.height == 24.0)
                .unwrap()
                .1;
            assert_eq!(title.x, viewport.width + 16.0 + 108.0 + 16.0);
            let details = text.2.iter().find(|area| area.x == viewport.width).unwrap();
            let divider_bottom = 48.0 + 16.0 + 108.0 + 16.0 + 1.0;
            assert_eq!(details.y, divider_bottom + 6.0);
            assert_eq!(details.y + details.height, size.height - 6.0);
            assert!(title.y < details.y);
            let information = find(message::plugin_information());
            assert_eq!(information.x, size.width - 264.0);
            let sidebar = text.2.iter().find(|area| area.x == information.x).unwrap();
            assert_eq!(sidebar.width, 264.0);
            assert_eq!(sidebar.y, details.y);
            assert_eq!(sidebar.height, details.height);
            assert_eq!(details.x + details.width, sidebar.x);
            let available = details.width - 32.0;
            let width = available.min(768.0);
            let left = details.x + 16.0 + (available - width) / 2.0;
            assert!(
                text.1
                    .iter()
                    .any(|area| area.x == left && area.width == width && area.y == information.y)
            );
            let bullets = text.0.iter().filter(|(label, _)| label == "•").count();
            assert_eq!(
                bullets,
                if padnorm_i18n::language() == padnorm_i18n::Language::ZhHans {
                    2
                } else {
                    1
                }
            );
            assert_eq!(information.y, divider_bottom + 16.0);
            assert_eq!(find(message::plugin_identifier()).x, information.x + 8.0);
            assert_eq!(find("example").y, find(message::plugin_identifier()).y);
            assert_eq!(
                find(message::plugin_global_configuration()).x,
                information.x
            );
            assert!(find("Toggle").y > find("MIT").y);
            assert!(text.0.iter().all(|(label, _)| !label.contains("21bb14f0")
                && !label.contains("c6d92129")
                && label != "GitHub Dark"));
            assert_eq!(find(message::plugin_version()).y, find("0.1.0").y);
            assert!(text.0.iter().all(|(label, _)| label != "v0.1.0"));
            assert!(online.y > local.y && viewport.contains(online.center()));
        }
        let default_output = padnorm_i18n::display::detail(
            message::other_configuration_default_output(),
            device.default_output.name(),
        );
        let labels = [
            message::ui_reload(),
            message::ui_save_apply(),
            message::ui_add(),
            message::mapping_reset_button(),
            message::mapping_reset_stick(),
            message::mapping_reset_trigger(),
            message::mapping_reset_region(),
            message::mapping_type_gamepad(),
            message::mapping_type_keyboard(),
            message::mapping_type_plugin(),
            message::ui_mouse(),
            message::ui_system(),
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
        let margin = ((size.width - 768.0) / 2.0).max(16.0);
        // 长译文会撑高整行，按分组边界检查两页的顺序与间距。
        let check_spacing = |current: Rectangle, next: Rectangle| {
            assert!(text.1.iter().any(|area| {
                area.position() == current.position()
                    && area.y + area.height + theme::SECTION_SPACING == next.y
            }));
        };
        if page == Some(pages::Page::Setting) {
            let repositories = section_header(message::settings_online_repositories(), margin);
            let mapping = section_header(message::settings_persistent_mapping(), margin);
            let appearance = section_header(message::settings_appearance(), margin);
            check_spacing(repositories, mapping);
            check_spacing(mapping, appearance);
            assert!(
                text.0
                    .iter()
                    .any(|(label, _)| label == repository::OFFICIAL_URL)
            );
            // 官方徽标和添加按钮按译文取宽，共用 16px 图标、8px 图文间距和内距。
            for name in [message::ui_official(), message::ui_add()] {
                let (_, label) = text.0.iter().find(|(value, _)| value == name).unwrap();
                assert!(
                    text.1.iter().any(|area| {
                        area.height == 32.0
                            && area.center_y() == label.center_y()
                            && area.x + 8.0 + 16.0 + 8.0 == label.x
                            && area.x + area.width == size.width - margin
                    }),
                    "{name}: {label:?}"
                );
            }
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
            assert_eq!(language_label.x, appearance.x + 16.0);
            assert_eq!(theme_label.y - language_label.y, 32.0 + 16.0);
            assert_eq!(language_label.x, theme_label.x);
            assert_eq!(language_value.x, theme_value.x);
            assert_eq!(language_value.width, theme_value.width);
            assert_eq!(language_value.height, theme_value.height);
            for value in [language_value, theme_value] {
                assert!(text.1.iter().any(|bounds| {
                    bounds.width == 200.0
                        && bounds.height == 32.0
                        && bounds.x + bounds.width == size.width - margin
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
            for (title, size) in [
                (message::settings_text_size(), padnorm_theme::TEXT_SIZE),
                (message::settings_caption_size(), padnorm_theme::CAPTION_SIZE),
            ] {
                let label = text.0.iter().find(|(label, _)| label == title).unwrap().1;
                let value = format!("{size} px");
                let selected = text.0.iter().find(|(label, _)| label == &value).unwrap().1;
                assert_eq!(label.x, language_label.x);
                assert_eq!(selected.x, language_value.x);
            }
            assert!(
                !text
                    .0
                    .iter()
                    .any(|(label, _)| label.contains("VID_") || label.contains("\\\\?\\hid"))
            );
        }
        if page == Some(pages::Page::OtherConfig) {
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
            assert_eq!(label.height, padnorm_theme::TEXT_SIZE);
            assert_eq!(hint.height, padnorm_theme::CAPTION_SIZE);
            assert_eq!(hint.x, label.x);
            assert_eq!(hint.y - label.y - label.height, 4.0);
            assert_eq!(label.union(hint).center_y(), select.center_y());
            assert_eq!(select.x + select.width, size.width - margin);
            assert!(text.1.iter().any(|area| {
                area.contains(label.center())
                    && area.contains(hint.center())
                    && area.x + area.width + 16.0 == select.x
            }));

            let output = section_header(message::other_configuration_output_model(), margin);
            assert_eq!(select.y, output.y + output.height + theme::SECTION_SPACING);
            assert_eq!(label.x, output.x + 16.0);
            let toggles: Vec<_> = text
                .0
                .iter()
                .filter(|(name, _)| name == message::other_configuration_touchpad_split())
                .map(|(_, bounds)| bounds)
                .collect();
            assert_eq!(toggles.len(), device.touchpads.len());
            let mut previous = output;
            for (index, toggle) in toggles.iter().enumerate() {
                let name = match (toggles.len(), index) {
                    (1, _) => message::gamepad_touchpad(),
                    (_, 0) => message::gamepad_left_touchpad(),
                    _ => message::gamepad_right_touchpad(),
                };
                let touchpad = section_header(name, margin);
                check_spacing(previous, touchpad);
                assert_eq!(toggle.x, label.x);
                assert!(toggle.y >= touchpad.y + touchpad.height + theme::SECTION_SPACING);
                previous = touchpad;
            }
        }
        let mut checked = 0;
        for (label, bounds) in &text.0 {
            if labels.contains(&label.as_str()) {
                assert!(
                    bounds.height <= padnorm_theme::TEXT_SIZE + 0.1,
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
                text_color: theme::Palette::default().foreground_secondary,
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
            theme::Palette::default().background,
        );
        if page == Some(pages::Page::Plugin) && size.width == 1016.0 {
            // 初始选中的是停用插件，在图标左侧的内距中检查完整选中底色。
            let (_, entry) = text
                .0
                .iter()
                .find(|(name, bounds)| name == "GitHub Theme" && bounds.x < 296.0)
                .unwrap();
            let x = (20.0 * 1.5) as usize;
            let y = (entry.center_y() * 1.5) as usize;
            let offset = (y * physical.width as usize + x) * 4;
            assert_eq!(
                &pixels[offset..offset + 4],
                theme::Palette::default().control.into_rgba8()
            );

            // 漏斗须能在搜索框上独立打开，菜单同时包含分类与排序。
            let cursor = mouse::Cursor::Available(Point::new(264.0, 80.0));
            let mut messages = Vec::new();
            view.as_widget_mut().update(
                &mut tree,
                &Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                Layout::new(&node),
                cursor,
                renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut messages),
                &viewport,
            );
            assert!(messages.is_empty());
            let mut popup = view
                .as_widget_mut()
                .overlay(
                    &mut tree,
                    Layout::new(&node),
                    renderer,
                    &viewport,
                    iced_controls::layout::Vector::ZERO,
                )
                .expect("应弹出插件分类与排序菜单");
            let menu = popup.as_overlay_mut();
            let menu_node = menu.layout(renderer, size);
            let mut items = TextBounds::default();
            menu.operate(Layout::new(&menu_node), renderer, &mut items);
            let by_name = message::plugin_sort_label(&message::plugin_sort_name());
            let by_time = message::plugin_sort_label(&message::plugin_sort_time());
            let by_recent = message::plugin_sort_label(&message::plugin_sort_recent());
            for name in [
                message::ui_all(),
                message::plugin_filter_downloadable(),
                message::plugin_filter_enabled(),
                message::plugin_filter_disabled(),
                &by_name,
                &by_time,
                &by_recent,
            ] {
                let line = items.0.iter().find(|(label, _)| label == name).unwrap().1;
                assert_eq!(line.height, padnorm_theme::TEXT_SIZE, "漏斗菜单换行 {name}");
            }
        }
        assert_eq!(
            pixels.len(),
            physical.width as usize * physical.height as usize * 4
        );
    }

    let runtime = <iced_controls::runtime::executor::Default as iced_controls::runtime::executor::Executor>::new().unwrap();
    let mut renderer = runtime
        .block_on(<Renderer as renderer::Headless>::new(
            theme::Palette::default().font(),
            padnorm_theme::TEXT_SIZE.into(),
            Some("wgpu"),
        ))
        .expect("多语言页面回归需要可用的GPU");
    // 窗口按钮使用整行高度，正文紧接在导航图标与内外留白之后。
    let bar = titlebar::Titlebar::new(false);
    let view = bar.view(
        palette,
        1.0,
        Message::ToggleSidebar,
        [None, None],
        Message::Exit,
        Message::Titlebar,
    );
    let mut header: Element<'_, Message> =
        iced_controls::layout::column![view, iced_controls::layout::space().height(Fill)].into();
    let mut tree = widget::Tree::new(&header);
    let size = Size::new(1200.0, 720.0);
    let node = header
        .as_widget_mut()
        .layout(&mut tree, &renderer, &Limits::new(size, size));
    assert_eq!(node.children()[0].size().height, 40.0);
    assert_eq!(node.children()[1].bounds().y, 40.0);
    let row = &node.children()[0].children()[0];
    let navigation = Layout::new(row).child(0);
    for button in navigation.children() {
        let icon = button.child(0).child(0).bounds();
        assert_eq!(button.bounds().size(), Size::new(24.0, 24.0));
        assert_eq!(icon.size(), Size::new(16.0, 16.0));
        assert_eq!(icon.center(), button.bounds().center());
    }
    let sidebar = navigation.child(0).child(0).child(0);
    let arrow = sidebar.child(1).child(0).bounds();
    assert_eq!(arrow.center_y(), sidebar.bounds().center_y());
    assert_eq!(arrow.center_x(), sidebar.bounds().center_x() + 2.0);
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
    let mut settings: padnorm_core::settings::Settings = serde_saphyr::from_str(
        "devices: {dualsense: {}}
controller_state:
  mapped:
    offline-controller: {name: DualSense Edge, model: dualsense_edge, targets: []}
    another-controller: {name: Xbox 360, model: xbox_360, targets: []}
",
    )
    .unwrap();
    let device = &models::DUALSENSE;
    let snapshots = [device, &models::STEAM_CONTROLLER, &models::XBOX_360]
        .map(|model| Arc::new(default_snapshot(&directory, model)));
    let output = Output::new(|_| {});
    let plugins_directory = directory.join("plugins");
    // 同时覆盖已注册和未能注册的插件条目。
    for (name, manifest) in [
        (
            "GitHub Theme",
            "id: example\nguid: 21bb14f0-e1fd-4ad6-b150-142cc0591ed0\nname: {en: GitHub Theme}\nauthor: Example\ndescription: {en: GitHub theme for PadNorm}\nversion: '0.1.0'\nlicense: MIT\nthemes: [{id: dark, name: {en: GitHub Dark}}]\nconfig_file: config.yaml\nreadme: {en: README_en.md, zh-hans: README_zh-hans.md}\nfiles: [config.yaml, README_en.md, README_zh-hans.md]\n",
        ),
        (
            "c6d92129-568b-4eca-a115-90931b1d6cc0",
            "name: {en: RC Filter}\n",
        ),
    ] {
        let plugin = plugins_directory.join("online").join(name);
        std::fs::create_dir_all(&plugin).unwrap();
        std::fs::write(plugin.join("manifest.yaml"), manifest).unwrap();
    }
    std::fs::write(
        plugins_directory.join("online/GitHub Theme/config.yaml"),
        "fields:\n  - {id: enabled, name: {en: Toggle}, description: {en: Example}, type: toggle, value: false}\n  - {id: strength, name: {en: Strength}, type: slider, min: 0, max: 1, step: 0.01, value: 0.12}\n",
    )
    .unwrap();
    let theme_dir = plugins_directory.join("online/GitHub Theme");
    std::fs::write(theme_dir.join("README_en.md"), "# Themes\n\n- Light").unwrap();
    std::fs::write(
        theme_dir.join("README_zh-hans.md"),
        "# 主题集\n\n- 浅色\n- 深色",
    )
    .unwrap();
    let registry = Arc::new(padnorm_core::plugins::Registry::load(&plugins_directory).unwrap());
    let (commands, _) = mpsc::channel();
    let sidebar = sidebar::Sidebar::new(
        commands.clone(),
        true,
        padnorm_platform::wait::Wake::new().unwrap(),
    );
    let panels = layout::Layout::new(WindowLayout::default());
    let merged = Size::new(MIN_MAIN_WIDTH + MIN_RIGHT_WIDTH, 720.0);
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
                pages::Page::Mapping,
                iced_controls::layout::space().into(),
                |_| (),
                |_| (),
                (),
            ),
            &mut renderer,
            Size::new(MIN_LEFT_WIDTH, 720.0),
            device,
            None,
        );
        settings.language = language;
        settings.restore_mapping = true;
        let mut pages = pages::Pages::new(
            directory.clone(),
            commands.clone(),
            padnorm_platform::wait::Wake::new().unwrap(),
            &settings,
            &GuiSettings::default(),
            Arc::default(),
            &output,
        );
        drop(pages.set_registry(registry.clone()));
        pages.select(Some((device, device.input_capabilities())));
        for snapshot in &snapshots {
            drop(pages.sync_profile(0, std::time::Instant::now(), snapshot.clone()));
        }
        let mut inspect = |pages: &pages::Pages, size, model| {
            let view = panels.workspace(
                palette,
                Rectangle::with_size(size),
                pages.active,
                pages.view(palette).map(|_| ()),
                |_| (),
            );
            check(view, &mut renderer, size, model, Some(pages.active));
        };
        let design_size = Size::new(1016.0, 672.0);
        inspect(&pages, design_size, device);
        for width in [merged.width, merged.width + 0.5, 800.0, 900.0] {
            inspect(&pages, Size::new(width, merged.height), device);
        }
        let edit = |message| {
            pages::Message::Mapping(mapping::workspace::Message::ForDevice(device.id, message))
        };
        drop(pages.update(edit(mapping::Message::Binding(
            padnorm_core::mapping::GamepadButton::South.into(),
            mapping::BindingEdit::Turbo(true),
        ))));
        inspect(&pages, merged, device);
        for selection in [
            Selection::LeftStick,
            Selection::Button(padnorm_core::mapping::GamepadButton::LeftTrigger),
            Selection::Touchpad(
                padnorm_core::mapping::TouchpadId::First
                    .region(padnorm_core::mapping::TouchpadSide::Whole),
            ),
        ] {
            drop(pages.update(edit(mapping::Message::Select(selection))));
            inspect(&pages, merged, device);
        }
        drop(pages.navigate(pages::Page::OtherConfig));
        inspect(&pages, design_size, device);
        for snapshot in &snapshots {
            pages.select(Some((
                snapshot.device,
                snapshot.device.input_capabilities(),
            )));
            inspect(&pages, merged, snapshot.device);
        }
        drop(pages.navigate(pages::Page::Setting));
        drop(pages.update(pages::Message::RepositoryUpdated(
            repository::Update::Index(repository::Index {
                source: settings.repositories.list().remove(0),
                plugins: Vec::new(),
                fetched_at: Some(1),
                error: None,
            }),
        )));
        inspect(&pages, merged, device);
        inspect(&pages, design_size, device);
        drop(pages.navigate(pages::Page::Plugin));
        use iced_controls::runtime::futures::StreamExt;
        use iced_controls::runtime::futures::stream;
        let mut documents = iced_controls::runtime::into_recipes(pages.subscription());
        let mut updates = documents.pop().unwrap().stream(Box::pin(stream::empty()));
        drop(pages.update(runtime.block_on(updates.next()).unwrap()));
        assert!(iced_controls::runtime::into_recipes(pages.subscription()).is_empty());
        inspect(&pages, design_size, device);
        for size in [
            merged,
            Size::new(800.0, 800.0),
            Size::new(900.0, 800.0),
            Size::new(1280.0, 800.0),
            Size::new(1600.0, 672.0),
        ] {
            inspect(&pages, size, device);
        }
    }
    padnorm_i18n::set_language(original_language);
    std::fs::remove_dir_all(directory).unwrap();
}
