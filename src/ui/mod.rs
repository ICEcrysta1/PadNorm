//! 应用窗口的布局和窗口生命周期，不负责设备转发。

#[expect(
    dead_code,
    unused_imports,
    reason = "公共控件模板供后续页面组合，暂未全部接入"
)]
mod controls;
mod left_sidebar;
mod main_page;
mod pages;
mod right_sidebar;
mod theme;
mod titlebar;

use std::{io, path::PathBuf, sync::mpsc, time::Duration};

use iced::widget::{column, container, pane_grid, responsive, sensor};
use iced::{Color, Element, Fill, Padding, Size, Subscription, Task, Theme, window};

use crate::settings::{MIN_LEFT_WIDTH, MIN_MAIN_WIDTH, MIN_RIGHT_WIDTH, Settings, WindowLayout};

const BODY_PADDING: f32 = 8.0;
const PANE_SPACING: f32 = 8.0;
const MIN_WINDOW_SIZE: Size = Size::new(
    MIN_LEFT_WIDTH + MIN_MAIN_WIDTH + MIN_RIGHT_WIDTH + 2.0 * PANE_SPACING + 2.0 * BODY_PADDING,
    720.0,
);

#[derive(Clone, Copy)]
enum Panel {
    Left,
    Main,
    Right,
}

#[derive(Clone)]
struct Panels {
    state: pane_grid::State<Panel>,
    // 设置页沿用同一个PaneGrid，将主区与属性区合为一块；映射布局继续保留。
    settings_state: pane_grid::State<Panel>,
    settings_split: pane_grid::Split,
    left_split: pane_grid::Split,
    right_split: pane_grid::Split,
    sidebar_widths: [f32; 2],
}

impl Panels {
    fn new(window: WindowLayout) -> Self {
        let (mut state, left) = pane_grid::State::new(Panel::Left);
        let (main, left_split) = state
            .split(pane_grid::Axis::Vertical, left, Panel::Main)
            .expect("固定布局中左栏存在");
        let (_, right_split) = state
            .split(pane_grid::Axis::Vertical, main, Panel::Right)
            .expect("固定布局中主页存在");
        let (mut settings_state, settings_left) = pane_grid::State::new(Panel::Left);
        let (_, settings_split) = settings_state
            .split(pane_grid::Axis::Vertical, settings_left, Panel::Main)
            .expect("设置布局中左栏存在");
        let mut panels = Self {
            state,
            settings_state,
            settings_split,
            left_split,
            right_split,
            sidebar_widths: [window.left_width, window.right_width],
        };
        panels.set_widths(
            window.left_width.max(MIN_LEFT_WIDTH).round(),
            window.right_width.max(MIN_RIGHT_WIDTH),
            Self::window_size(window).width - 2.0 * BODY_PADDING,
        );
        panels
    }

    fn window_size(window: WindowLayout) -> Size {
        Size::new(
            (window.left_width.max(MIN_LEFT_WIDTH).round()
                + window.main_width.max(MIN_MAIN_WIDTH)
                + window.right_width.max(MIN_RIGHT_WIDTH)
                + 2.0 * PANE_SPACING
                + 2.0 * BODY_PADDING)
                .max(MIN_WINDOW_SIZE.width),
            window.height.max(MIN_WINDOW_SIZE.height),
        )
    }

    fn widths(&self, size: Size) -> [f32; 3] {
        let regions = self.state.layout().pane_regions(
            PANE_SPACING,
            MIN_LEFT_WIDTH.min(MIN_RIGHT_WIDTH),
            size,
        );
        let mut widths = [0.0; 3];
        for (pane, panel) in self.state.iter() {
            let index = match panel {
                Panel::Left => 0,
                Panel::Main => 1,
                Panel::Right => 2,
            };
            widths[index] = regions[pane].width;
        }
        widths
    }

    fn set_widths(&mut self, left: f32, right: f32, width: f32) {
        self.state
            .resize(self.left_split, (left + PANE_SPACING / 2.0) / width);
        self.settings_state
            .resize(self.settings_split, (left + PANE_SPACING / 2.0) / width);
        self.state.resize(
            self.right_split,
            1.0 - (right + PANE_SPACING / 2.0) / (width - left - PANE_SPACING),
        );
        self.sidebar_widths = [left, right];
    }

    fn constrain(&mut self, size: Size) {
        // 保留侧栏目标宽度，避免原生比例缩放和DPI取整误差逐帧改变侧栏。
        let [mut left, mut right] = self.sidebar_widths;
        let available = size.width - MIN_MAIN_WIDTH - 2.0 * PANE_SPACING;
        if left + right > available {
            // 中心已达最小宽度后，才按两栏超出最小宽度的比例收缩。
            let scale = (available - MIN_LEFT_WIDTH - MIN_RIGHT_WIDTH)
                / (left + right - MIN_LEFT_WIDTH - MIN_RIGHT_WIDTH);
            left = (MIN_LEFT_WIDTH + (left - MIN_LEFT_WIDTH) * scale)
                .round()
                .clamp(MIN_LEFT_WIDTH, (available - MIN_RIGHT_WIDTH).floor());
            right = available - left;
        }
        self.set_widths(left, right, size.width);
    }

    fn resize(&mut self, event: pane_grid::ResizeEvent, size: Size) {
        self.constrain(size);
        let [mut left, mut right] = self.sidebar_widths;
        // 两个边界均限制中心宽度，只调整相邻两区。
        if event.split == self.left_split {
            left = (size.width * event.ratio - PANE_SPACING / 2.0)
                .round()
                .clamp(
                    MIN_LEFT_WIDTH,
                    (size.width - right - MIN_MAIN_WIDTH - 2.0 * PANE_SPACING).floor(),
                );
        } else {
            right = ((size.width - left - PANE_SPACING) * (1.0 - event.ratio) - PANE_SPACING / 2.0)
                .round()
                .clamp(
                    MIN_RIGHT_WIDTH,
                    size.width - left - MIN_MAIN_WIDTH - 2.0 * PANE_SPACING,
                );
        }
        self.set_widths(left, right, size.width);
    }
}

struct Window {
    should_stop: fn() -> bool,
    titlebar: titlebar::Titlebar,
    left_sidebar: left_sidebar::Sidebar,
    main_page: main_page::MainPage,
    panels: Panels,
    panels_size: Size,
    height: f32,
    settings_path: PathBuf,
    errors: mpsc::Sender<io::Error>,
}

#[derive(Debug, Clone)]
enum Message {
    Exit,
    Titlebar(titlebar::Message),
    LeftSidebar(left_sidebar::Message),
    MainPage(main_page::Message),
    PanelsResized(pane_grid::ResizeEvent, Size),
    PanelsSizeChanged(Size),
    WindowSizeChanged(Size),
}

pub(crate) fn run(
    should_stop: fn() -> bool,
    commands: mpsc::Sender<crate::devices::Command>,
    statuses: mpsc::Receiver<crate::devices::Status>,
    settings: &Settings,
    wake: crate::plugins::runtime::Wake,
) -> io::Result<()> {
    let (errors, receiver) = mpsc::channel();
    let left_sidebar =
        left_sidebar::Sidebar::new(commands.clone(), statuses, settings.debug, wake.clone());
    let directory = crate::settings::directory()?;
    let settings_path = directory.join("settings.yaml");
    let main_page = main_page::MainPage::new(
        directory,
        commands,
        wake,
        settings.repositories.clone(),
        settings.restore_mapping,
        settings.theme.clone(),
    );
    let panels = Panels::new(settings.window);
    let size = Panels::window_size(settings.window);
    iced::application(
        move || {
            let mut main_page = main_page.clone();
            let load = main_page
                .select(left_sidebar.selected_model())
                .map(Message::MainPage);
            let load_theme = main_page.load_theme().map(Message::MainPage);
            (
                Window {
                    should_stop,
                    titlebar: titlebar::Titlebar::default(),
                    left_sidebar: left_sidebar.clone(),
                    main_page,
                    panels: panels.clone(),
                    panels_size: Size::new(size.width - 2.0 * BODY_PADDING, size.height),
                    height: size.height,
                    settings_path: settings_path.clone(),
                    errors: errors.clone(),
                },
                Task::batch([load, load_theme]),
            )
        },
        Window::update,
        Window::view,
    )
    .title("PadNorm")
    .window(window::Settings {
        size,
        min_size: Some(MIN_WINDOW_SIZE),
        position: window::Position::Centered,
        decorations: true,
        transparent: true,
        visible: false,
        exit_on_close_request: false,
        ..window::Settings::default()
    })
    .theme(Theme::Dark)
    .style(|_, _| iced::theme::Style {
        background_color: Color::TRANSPARENT,
        text_color: theme::text(),
    })
    .subscription(Window::subscription)
    // SVG 使用栅格化抗锯齿，控件描边使用距离场抗锯齿，三角形引线启用 MSAA。
    .antialiasing(true)
    .run()
    .map_err(io::Error::other)?;
    receiver.try_recv().map_or(Ok(()), Err)
}

impl Window {
    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Exit => {
                let [left_width, main_width, right_width] = self.panels.widths(self.panels_size);
                let window = WindowLayout {
                    left_width,
                    main_width,
                    right_width,
                    height: self.height,
                };
                if let Err(error) = Settings::save_window_at(&self.settings_path, window) {
                    let _ = self.errors.send(io::Error::new(
                        error.kind(),
                        i18n!(err_ui_save_layout, error = error),
                    ));
                }
                iced::exit()
            }
            Message::MainPage(message) => {
                let revision = theme::revision();
                let task = self.main_page.update(message).map(Message::MainPage);
                if revision != theme::revision() {
                    Task::batch([task, self.titlebar.refresh_theme().map(Message::Titlebar)])
                } else {
                    task
                }
            }
            Message::PanelsResized(event, size) => {
                self.panels.resize(event, size);
                Task::none()
            }
            Message::PanelsSizeChanged(size) => {
                self.panels.constrain(size);
                self.panels_size = size;
                Task::none()
            }
            Message::WindowSizeChanged(size) => {
                self.height = size.height;
                Task::none()
            }
            Message::LeftSidebar(message) => {
                let navigation = if let left_sidebar::Message::Navigate(page) = &message {
                    self.main_page.navigate(*page).map(Message::MainPage)
                } else {
                    Task::none()
                };
                let status = if let left_sidebar::Message::Status(status) = &message {
                    self.main_page.status(status).map(Message::MainPage)
                } else {
                    Task::none()
                };
                self.left_sidebar.update(message);
                let selection = self
                    .main_page
                    .select(self.left_sidebar.selected_model())
                    .map(Message::MainPage);
                Task::batch([navigation, selection, status])
            }
            Message::Titlebar(message) => match self.titlebar.update(message) {
                Ok(task) => task.map(Message::Titlebar),
                Err(error) => {
                    let _ = self.errors.send(io::Error::other(error));
                    iced::exit()
                }
            },
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        // 关闭请求与停止信号共用保存布局后的退出路径。
        Subscription::batch([
            window::close_requests().map(|_| Message::Exit),
            self.titlebar.subscription().map(Message::Titlebar),
            self.left_sidebar.subscription().map(Message::LeftSidebar),
            self.main_page.subscription().map(Message::MainPage),
            iced::time::every(Duration::from_millis(100))
                .with(self.should_stop)
                .filter_map(|(should_stop, _)| should_stop().then_some(Message::Exit)),
        ])
    }

    fn view(&self) -> Element<'_, Message> {
        let panels = responsive(move |size| {
            let settings = self.main_page.active == main_page::Page::Setting;
            let state = if settings {
                &self.panels.settings_state
            } else {
                &self.panels.state
            };
            pane_grid(state, |_, panel, _| {
                let content = match panel {
                    Panel::Left => self.left_sidebar.view(
                        self.main_page.active,
                        self.main_page.profiles().map(Message::MainPage),
                        Message::LeftSidebar,
                    ),
                    Panel::Main => self.main_page.view().map(Message::MainPage),
                    Panel::Right => {
                        right_sidebar::view(self.main_page.properties()).map(Message::MainPage)
                    }
                };
                pane_grid::Content::new(content)
            })
            .spacing(PANE_SPACING)
            .min_size(MIN_LEFT_WIDTH.min(MIN_RIGHT_WIDTH))
            .style(|iced_theme| {
                let mut style = pane_grid::default(iced_theme);
                style.hovered_split.color = theme::drag_handle();
                style.picked_split.color = theme::drag_handle();
                style
            })
            .on_resize(4, move |mut event| {
                if settings {
                    event.split = self.panels.left_split;
                }
                Message::PanelsResized(event, size)
            })
            .into()
        });
        let body = container(sensor(panels).on_resize(Message::PanelsSizeChanged))
            .width(Fill)
            .height(Fill)
            .padding(Padding {
                top: 0.0,
                ..Padding::new(BODY_PADDING)
            })
            .style(|_| container::background(theme::background()));
        sensor(column![self.titlebar.view().map(Message::Titlebar), body])
            .on_resize(Message::WindowSizeChanged)
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "需要GPU的多语言页面布局回归"]
    fn localized_pages_keep_controls_single_line_at_minimum_width() {
        use iced::advanced::{Layout, Renderer as _, layout, mouse, renderer, widget};
        use iced::{Rectangle, Renderer};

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
                _: iced::Vector,
                _: &mut dyn widget::operation::Scrollable,
            ) {
                self.2.push(bounds);
            }
        }

        fn check<Message>(mut view: Element<'_, Message>, renderer: &mut Renderer, size: Size) {
            let mut tree = widget::Tree::new(&view);
            let node =
                view.as_widget_mut()
                    .layout(&mut tree, renderer, &layout::Limits::new(size, size));
            let mut text = TextBounds::default();
            view.as_widget_mut()
                .operate(&mut tree, Layout::new(&node), renderer, &mut text);
            let plugin_headers: Vec<_> = [i18n!(local_plugins), i18n!(online_plugins)]
                .into_iter()
                .filter_map(|name| text.0.iter().find(|(label, _)| label == name))
                .map(|(_, title)| {
                    *text
                        .1
                        .iter()
                        .filter(|bounds| {
                            bounds.width >= size.width - 40.1 && bounds.contains(title.center())
                        })
                        .min_by(|a, b| a.height.total_cmp(&b.height))
                        .unwrap()
                })
                .collect();
            if plugin_headers.len() == 2 {
                let filters: Vec<_> = text
                    .0
                    .iter()
                    .filter(|(label, _)| label == i18n!(filter_all))
                    .map(|(_, label)| {
                        *text
                            .1
                            .iter()
                            .find(|bounds| bounds.height == 36.0 && bounds.contains(label.center()))
                            .unwrap()
                    })
                    .collect();
                assert_eq!(filters.len(), 2);
                assert_eq!(plugin_headers[0].height, plugin_headers[1].height);
                for (header, filter) in plugin_headers.iter().zip(&filters) {
                    assert!(
                        (filter.y - header.y - header.height - 16.0).abs() < 0.1,
                        "插件库标题与筛选栏间距异常：{header:?} {filter:?}"
                    );
                }
                let viewport = text.2.first().unwrap();
                assert!((viewport.y - filters[0].y - filters[0].height - 16.0).abs() < 0.1);
                assert!(plugin_headers[1].y >= viewport.y);
                assert!(
                    plugin_headers[1].y + plugin_headers[1].height <= viewport.y + viewport.height
                );
            }
            let labels = [
                i18n!(reload),
                i18n!(save_apply),
                i18n!(defaults),
                i18n!(add),
                i18n!(check_updates),
                i18n!(install_file),
                i18n!(reset_button),
                i18n!(reset_stick),
                i18n!(reset_trigger),
                i18n!(reset_region),
                i18n!(gamepad),
                i18n!(keyboard),
                i18n!(mouse),
                i18n!(system),
                i18n!(filter_all),
                i18n!(filter_enabled),
                i18n!(filter_disabled),
                i18n!(mapping_loaded),
                i18n!(mapping_saved),
                i18n!(mapping_dirty),
                i18n!(default_profile),
                i18n!(persistent_mapping),
                i18n!(restore_mapping),
                i18n!(interface_language),
                i18n!(color_theme),
                i18n!(default_theme),
                "DualSense Edge",
                "Xbox 360",
            ];
            if let Some((_, mapping)) = text
                .0
                .iter()
                .find(|(label, _)| label == i18n!(persistent_mapping))
            {
                let repositories = text
                    .0
                    .iter()
                    .find(|(label, _)| label == i18n!(online_repositories))
                    .unwrap()
                    .1;
                let other = text
                    .0
                    .iter()
                    .find(|(label, _)| label == i18n!(settings_other))
                    .unwrap()
                    .1;
                assert!(repositories.y < mapping.y && mapping.y < other.y);
                let language_label = text
                    .0
                    .iter()
                    .find(|(label, _)| label == i18n!(interface_language))
                    .unwrap()
                    .1;
                let theme_label = text
                    .0
                    .iter()
                    .find(|(label, _)| label == i18n!(color_theme))
                    .unwrap()
                    .1;
                let language_value = text
                    .0
                    .iter()
                    .find(|(label, _)| label == &crate::i18n::language().to_string())
                    .unwrap()
                    .1;
                let theme_value = text
                    .0
                    .iter()
                    .find(|(label, _)| label == i18n!(default_theme))
                    .unwrap()
                    .1;
                assert_eq!(language_label.x, theme_label.x);
                assert_eq!(language_value.x, theme_value.x);
                assert_eq!(language_value.width, theme_value.width);
                assert_eq!(language_value.height, theme_value.height);
                for value in [language_value, theme_value] {
                    assert!(text.1.iter().any(|bounds| {
                        bounds.width == 200.0
                            && bounds.height == 30.0
                            && bounds.contains(value.center())
                    }));
                }
                let language_hint = text
                    .0
                    .iter()
                    .find(|(label, _)| label == i18n!(interface_language_hint))
                    .unwrap()
                    .1;
                let theme_hint = text
                    .0
                    .iter()
                    .find(|(label, _)| label == i18n!(color_theme_hint))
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
            let mut checked = 0;
            for (label, bounds) in text.0 {
                if label == i18n!(add) {
                    let width = text
                        .1
                        .iter()
                        .filter(|container| {
                            container.height == 30.0 && container.contains(bounds.center())
                        })
                        .map(|container| container.width)
                        .min_by(f32::total_cmp)
                        .expect("添加按钮应有30px高的容纳框");
                    assert!(width >= 100.0, "添加按钮小于100px：{width}");
                    if crate::i18n::language() == crate::settings::Language::En {
                        assert_eq!(width, 100.0);
                    }
                }
                if labels.contains(&label.as_str()) {
                    assert!(
                        bounds.height <= theme::TEXT_LINE_HEIGHT + 0.1,
                        "{:?} {size:?} 控件文字换行：{label} {bounds:?}",
                        crate::i18n::language()
                    );
                    assert!(
                        bounds.x >= 0.0 && bounds.x + bounds.width <= size.width + 0.1,
                        "{:?} {size:?} 控件文字越界：{label} {bounds:?}",
                        crate::i18n::language()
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
                    text_color: theme::text(),
                },
                Layout::new(&node),
                mouse::Cursor::Unavailable,
                &viewport,
            );
            let physical = Size::new((size.width * 1.5) as u32, (size.height * 1.5) as u32);
            let pixels =
                renderer::Headless::screenshot(renderer, physical, 1.5, theme::background());
            assert_eq!(
                pixels.len(),
                physical.width as usize * physical.height as usize * 4
            );
            if plugin_headers.len() == 2
                && crate::i18n::language() == crate::settings::Language::ZhHans
            {
                let path = std::env::temp_dir()
                    .join(format!("padnorm-plugin-search-layout-{}.png", size.width));
                resvg::tiny_skia::Pixmap::from_vec(
                    pixels,
                    resvg::tiny_skia::IntSize::from_wh(physical.width, physical.height).unwrap(),
                )
                .unwrap()
                .save_png(&path)
                .unwrap();
                println!("插件页绘制截图：{}", path.display());
            }
        }

        let runtime = <iced::executor::Default as iced::executor::Executor>::new().unwrap();
        let mut renderer = runtime
            .block_on(<Renderer as renderer::Headless>::new(
                theme::FONT,
                theme::TEXT_SIZE.into(),
                Some("wgpu"),
            ))
            .expect("多语言页面回归需要可用的GPU");
        let directory =
            std::env::temp_dir().join(format!("padnorm-i18n-layout-{}", std::process::id()));
        let settings = Settings::load_at(&directory.join("settings.yaml")).unwrap();
        let device = crate::devices::gamepad::find("dualsense_5").unwrap();
        crate::mapping::Profile::load_active(&directory, &settings, device).unwrap();
        let snapshot = crate::mapping::Snapshot::read(&directory, device).unwrap();
        let mapping = pages::button_mapping::Page::new(directory.clone(), snapshot.clone());
        let mut saved = mapping.clone();
        drop(
            saved.update(pages::button_mapping::Message::Written(Ok(Box::new(
                snapshot,
            )))),
        );
        let mut dirty = mapping.clone();
        drop(dirty.update(pages::button_mapping::Message::Binding(
            pages::button_mapping::BindingEdit::Turbo(true),
        )));
        let previous_registry = crate::plugins::registry().unwrap();
        let plugins_directory = directory.join("plugins");
        for (name, guid) in [
            ("GitHub Theme", "21bb14f0-e1fd-4ad6-b150-142cc0591ed0"),
            ("RC Filter", "00000000-0000-4000-8000-000000000001"),
        ] {
            let plugin = plugins_directory.join("online").join(name);
            std::fs::create_dir_all(&plugin).unwrap();
            std::fs::write(
                plugin.join("manifest.yaml"),
                format!("id: example\nguid: {guid}\nname: {{en: {name}}}\nversion: '0.1.0'\n"),
            )
            .unwrap();
        }
        let mut registry = crate::plugins::Registry::load(&plugins_directory).unwrap();
        registry
            .preferences
            .entry("00000000-0000-4000-8000-000000000001".into())
            .or_default()
            .enabled = false;
        crate::plugins::publish(registry).unwrap();
        let (commands, _) = mpsc::channel();
        let plugins =
            pages::plugin::Page::new(commands, crate::plugins::runtime::Wake::new().unwrap());
        let catalog = crate::plugins::repository::Catalog::default();
        let original_language = crate::i18n::language();
        for language in [
            crate::settings::Language::ZhHans,
            crate::settings::Language::ZhHant,
            crate::settings::Language::En,
            crate::settings::Language::Ja,
            crate::settings::Language::Ko,
            crate::settings::Language::Fr,
            crate::settings::Language::De,
        ] {
            crate::i18n::set_language(language);
            let mut settings = pages::setting::Page::new(
                directory.join("settings.yaml"),
                Default::default(),
                true,
                None,
            );
            drop(settings.update(pages::setting::Message::MappingsLoaded(
                Default::default(),
                Ok(std::collections::BTreeMap::from([
                    ("offline-controller".into(), "DualSense Edge".into()),
                    ("another-controller".into(), "Xbox 360".into()),
                ])),
            )));
            for width in [MIN_MAIN_WIDTH, MIN_MAIN_WIDTH + 0.5, 800.0, 900.0] {
                check(mapping.view(), &mut renderer, Size::new(width, 720.0));
            }
            check(
                saved.view(),
                &mut renderer,
                Size::new(MIN_MAIN_WIDTH, 720.0),
            );
            check(
                dirty.view(),
                &mut renderer,
                Size::new(MIN_MAIN_WIDTH, 720.0),
            );
            let merged = Size::new(MIN_MAIN_WIDTH + PANE_SPACING + MIN_RIGHT_WIDTH, 720.0);
            check(settings.view(), &mut renderer, merged);
            for size in [
                merged,
                Size::new(800.0, 800.0),
                Size::new(900.0, 800.0),
                Size::new(1280.0, 800.0),
            ] {
                check(plugins.view(&catalog, false), &mut renderer, size);
            }
            check(
                mapping.properties(),
                &mut renderer,
                Size::new(MIN_RIGHT_WIDTH, 720.0),
            );
            use pages::button_mapping::selection::Selection;
            let mut properties = mapping.clone();
            for selection in [
                Selection::LeftStick,
                Selection::Button(crate::mapping::dualsense::Button::L2.into()),
                Selection::Touchpad(crate::mapping::dualsense::TouchpadSide::Left),
            ] {
                drop(properties.update(pages::button_mapping::Message::Select(selection)));
                check(
                    properties.properties(),
                    &mut renderer,
                    Size::new(MIN_RIGHT_WIDTH, 720.0),
                );
            }
        }
        crate::i18n::set_language(original_language);
        crate::plugins::publish((*previous_registry).clone()).unwrap();
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn resizing_preserves_other_sidebar_and_minimum_widths() {
        let mut panels = Panels::new(WindowLayout::default());
        let initial = Size::new(
            Panels::window_size(WindowLayout::default()).width - 2.0 * BODY_PADDING,
            672.0,
        );
        assert_eq!(panels.widths(initial), [280.0, MIN_MAIN_WIDTH, 440.0]);

        for size in [
            initial,
            Size::new(1376.0, 672.0),
            Size::new(1376.25, 672.0),
            Size::new(1376.5, 672.0),
            Size::new(1376.75, 672.0),
            Size::new(2384.0, 1032.0),
        ] {
            panels.constrain(size);
            for (split, unchanged) in [(panels.left_split, 2), (panels.right_split, 0)] {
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
                    let settings_regions = panels.settings_state.layout().pane_regions(
                        PANE_SPACING,
                        MIN_LEFT_WIDTH.min(MIN_RIGHT_WIDTH),
                        size,
                    );
                    for (pane, panel) in panels.settings_state.iter() {
                        assert_eq!(
                            settings_regions[pane].width,
                            match panel {
                                Panel::Left => after[0],
                                Panel::Main => after[1] + after[2] + PANE_SPACING,
                                Panel::Right => unreachable!("设置布局不含独立属性栏"),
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
                Size::new(1376.0, 672.0),
                Size::new(1376.25, 672.0),
                Size::new(1376.5, 672.0),
                Size::new(1376.75, 672.0),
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
        assert_eq!(size, Size::new(1792.5, window.height));
        let body = Size::new(size.width - 2.0 * BODY_PADDING, 832.0);
        let panels = Panels::new(window);
        assert_eq!(panels.widths(body), [310.0, 950.0, 500.5]);

        let small = WindowLayout {
            left_width: 1.0,
            main_width: 1.0,
            right_width: 1.0,
            height: 1.0,
        };
        let size = Panels::window_size(small);
        assert_eq!(size, MIN_WINDOW_SIZE);
        let panels = Panels::new(small);
        assert_eq!(
            panels.widths(Size::new(size.width - 2.0 * BODY_PADDING, 672.0)),
            [280.0, MIN_MAIN_WIDTH, 400.0]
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

        let size = Size::new(1456.0, 772.0);
        panels.constrain(size);
        let [left, main, right] = panels.widths(size);
        assert_eq!(main, MIN_MAIN_WIDTH);
        assert!((MIN_LEFT_WIDTH..360.0).contains(&left));
        assert!((MIN_RIGHT_WIDTH..480.0).contains(&right));

        let size = Size::new(MIN_WINDOW_SIZE.width - 2.0 * BODY_PADDING, 672.0);
        panels.constrain(size);
        assert_eq!(panels.widths(size), [280.0, MIN_MAIN_WIDTH, 400.0]);

        let size = Size::new(1628.0, 772.0);
        panels.constrain(size);
        assert_eq!(panels.widths(size), [280.0, 932.0, 400.0]);
    }
}
