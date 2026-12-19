//! 应用窗口的布局和窗口生命周期，不负责设备转发。

use std::future::Future;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::Duration;

use fs_kit::watch;
use fs_kit::watch::Refresh;
use iced_controls::Element;
use iced_controls::graphics::theme_reveal;
use iced_controls::interaction::sensor;
use iced_controls::layout::Fill;
use iced_controls::layout::Padding;
use iced_controls::layout::Size;
use iced_controls::layout::Vector;
use iced_controls::layout::column;
use iced_controls::layout::container;
use iced_controls::layout::pane_grid;
use iced_controls::layout::panel as control_panel;
use iced_controls::layout::responsive;
use iced_controls::layout::scrollable;
use iced_controls::layout::stack;
use iced_controls::runtime::Subscription;
use iced_controls::runtime::Task;
use iced_controls::runtime::futures::SinkExt;
use iced_controls::runtime::futures::Stream;
use iced_controls::runtime::futures::StreamExt;
use iced_controls::runtime::futures::stream;
use iced_controls::runtime::window;
use iced_controls::style::Color;
use iced_controls::style::Style;
use iced_controls::style::Theme;
use padnorm_core::app::Session;
use padnorm_core::app::Shutdown;
use padnorm_core::files::background::Background;
use padnorm_core::files::background::stop_refreshes;
use padnorm_core::integrations::errors::to_text;
use padnorm_core::integrations::output::Category;
use padnorm_core::integrations::output::Event;
use padnorm_core::integrations::output::Output;
use padnorm_i18n::display::APP_NAME;
use padnorm_message::Text;
use padnorm_platform::directory_watch::ChangeWatch;

use super::configuration::GUI_CONFIG_FILE;
use super::configuration::GuiSettings;
use super::configuration::WindowLayout;
use super::display::Screen;
use super::pages::catalog;
use super::pages::left;
use super::pages::main;
use super::pages::setting;
use super::theme::Palette;
use super::titlebar;

const BODY_PADDING: f32 = 8.0;
const PANE_SPACING: f32 = 4.0;
const MIN_LEFT_WIDTH: f32 = 220.0;
const MIN_MAIN_WIDTH: f32 = 468.0;
const MIN_RIGHT_WIDTH: f32 = 340.0;
const MIN_PANELS_WIDTH: f32 =
    MIN_LEFT_WIDTH + MIN_MAIN_WIDTH + MIN_RIGHT_WIDTH + 2.0 * PANE_SPACING;
const MIN_WINDOW_SIZE: Size = Size::new(MIN_PANELS_WIDTH + BODY_PADDING, 720.0);

fn clamp_widths(mut window: WindowLayout) -> WindowLayout {
    for (width, minimum) in [
        (&mut window.left_width, MIN_LEFT_WIDTH),
        (&mut window.main_width, MIN_MAIN_WIDTH),
        (&mut window.right_width, MIN_RIGHT_WIDTH),
    ] {
        if width.is_finite() {
            *width = width.max(minimum);
        }
    }
    window
}

// 后台态（最小化或前台全屏）由轮询更新，流光据此停表；并排可见失焦不算后台。
// 奇偶即后台态（偶前台/奇后台），数值本身是翻转代数；标志与代数同在一个原子量，
// 绘制线程一次读取即得一致快照，不会撞上「标志已翻转、代数尚未递增」的中间态。
static BACKGROUND: AtomicU64 = AtomicU64::new(0);

/// 移动窗口与进入后台共用暂停计时，缩放时继续绘制。
pub(super) fn svg_animation_status() -> iced_controls::graphics::AnimationStatus {
    let background = BACKGROUND.load(Ordering::Relaxed);
    let (movement, moving) = padnorm_platform::window::move_state();
    // 任一来源的切换都要留下记录，即使暂停和恢复之间没有重绘。
    iced_controls::graphics::AnimationStatus {
        background: (
            background.wrapping_add(movement),
            background & 1 == 1 || moving,
        ),
        resizing: padnorm_platform::window::resize_state(),
    }
}

fn set_background(paused: bool) {
    // 单写者（轮询）；仅实际翻转时递增，奇偶随之切到目标态。
    let current = BACKGROUND.load(Ordering::Relaxed) & 1 == 1;
    if current != paused {
        BACKGROUND.fetch_add(1, Ordering::Relaxed);
    }
}

#[derive(Clone, Copy)]
enum Panel {
    Left,
    Main,
    Right,
}

#[derive(Clone)]
struct Panels {
    state: pane_grid::State<Panel>,
    // 其他配置与设置页合并主区与属性区，两种布局复用左侧分隔线。
    merged: pane_grid::State<Panel>,
    left_split: Option<pane_grid::Split>,
    right_split: pane_grid::Split,
    sidebar_widths: [f32; 2],
}

impl Panels {
    fn new(window: WindowLayout) -> Self {
        let window = clamp_widths(window);
        Self::layout(
            true,
            [window.left_width.round(), window.right_width],
            Self::window_size(window).width - BODY_PADDING,
        )
    }

    #[expect(clippy::expect_used, reason = "只拆分同一布局中刚创建的固定窗格")]
    fn layout(visible: bool, [left, right]: [f32; 2], width: f32) -> Self {
        let (mut state, first) =
            pane_grid::State::new(if visible { Panel::Left } else { Panel::Main });
        let (main, left_split) = if visible {
            let (main, split) = state
                .split(pane_grid::Axis::Vertical, first, Panel::Main)
                .expect("固定布局中左栏存在");
            (main, Some(split))
        } else {
            (first, None)
        };
        let merged = state.clone();
        let (_, right_split) = state
            .split(pane_grid::Axis::Vertical, main, Panel::Right)
            .expect("固定布局中主页存在");
        let mut panels = Self {
            state,
            merged,
            left_split,
            right_split,
            sidebar_widths: [left, right],
        };
        panels.set_widths(left, right, width);
        panels
    }

    fn toggle_sidebar(&mut self, size: Size) {
        *self = Self::layout(self.left_split.is_none(), self.sidebar_widths, size.width);
    }

    fn window_size(window: WindowLayout) -> Size {
        let window = clamp_widths(window);
        Size::new(
            (window.left_width.round()
                + window.main_width
                + window.right_width
                + 2.0 * PANE_SPACING
                + BODY_PADDING)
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
        // 隐藏只影响当前显示，保存时将临时让给主区的宽度还给左栏。
        if self.left_split.is_none() {
            widths[0] = self.sidebar_widths[0];
            widths[1] -= widths[0] + PANE_SPACING;
        }
        widths
    }

    fn main_and_right_width(&self, width: f32, left: f32) -> f32 {
        if self.left_split.is_some() {
            width - left - PANE_SPACING
        } else {
            width
        }
    }

    fn set_widths(&mut self, left: f32, right: f32, width: f32) {
        if let Some(split) = self.left_split {
            let ratio = (left + PANE_SPACING / 2.0) / width;
            self.state.resize(split, ratio);
            self.merged.resize(split, ratio);
        }
        self.state.resize(
            self.right_split,
            1.0 - (right + PANE_SPACING / 2.0) / self.main_and_right_width(width, left),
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
        if Some(event.split) == self.left_split {
            left = (size.width * event.ratio - PANE_SPACING / 2.0)
                .round()
                .clamp(
                    MIN_LEFT_WIDTH,
                    (size.width - right - MIN_MAIN_WIDTH - 2.0 * PANE_SPACING).floor(),
                );
        } else {
            right = (self.main_and_right_width(size.width, left) * (1.0 - event.ratio)
                - PANE_SPACING / 2.0)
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
    output: Output,
    closing: bool,
    titlebar: titlebar::Titlebar,
    left_sidebar: left::Sidebar,
    main_page: main::MainPage,
    theme_change: Option<ThemeChange>,
    screen: Screen,
    panels: Panels,
    panels_size: Size,
    height: f32,
    directory: PathBuf,
    gui_config: Result<GuiSettings, Text>,
    errors: mpsc::Sender<io::Error>,
}

enum ThemeChange {
    Capturing(Box<Palette>),
    Revealing(window::Screenshot),
}

async fn save_window_layout(path: PathBuf, window: WindowLayout, output: Output) {
    let _ = Background::Save(Category::App, output)
        .run(move || {
            GuiSettings::update_at(&path, |settings| {
                settings.window = clamp_widths(window);
                Ok(())
            })
            .map(|_| ())
            .map_err(|error| {
                io::Error::other(padnorm_message::message::err_ui_save_layout(
                    &padnorm_core::integrations::errors::to_text(&error),
                ))
            })
        })
        .await;
}

#[derive(Debug, Clone)]
enum Message {
    Exit,
    ThemeFrame(u64, Option<window::Screenshot>),
    Titlebar(titlebar::Message),
    ToggleSidebar,
    LeftSidebar(left::Message),
    MainPage(main::Message),
    Display(Vec<Event>),
    GuiConfig(Result<GuiSettings, Text>),
    PanelsResized(pane_grid::ResizeEvent, Size),
    PanelsSizeChanged(Size),
    WindowSizeChanged(Size),
    BackgroundChanged,
}

pub(super) fn run(
    screen: Screen,
    Session {
        settings,
        commands,
        revision,
        shutdown,
    }: Session<'_>,
    directory: PathBuf,
    loaded_gui: Result<GuiSettings, Text>,
    output: &Output,
) -> io::Result<()> {
    let (errors, receiver) = mpsc::channel();
    if let Err(error) = &loaded_gui {
        output.error(Category::Settings, error.clone());
    }
    let gui = loaded_gui.as_ref().cloned().unwrap_or_default();
    let left_sidebar = left::Sidebar::new(commands.clone(), gui.debug, shutdown.wake.clone());
    let main_page = main::MainPage::new(
        directory.clone(),
        commands,
        shutdown.wake.clone(),
        settings,
        &gui,
        revision,
        output,
    );
    let panels = Panels::new(gui.window);
    let size = Panels::window_size(gui.window);
    let wait_for_theme = gui.theme.is_some();
    let output = output.clone();
    let shutdown_on_exit = shutdown.clone();
    iced_controls::runtime::application(
        move || {
            let mut main_page = main_page.clone();
            let load = main_page
                .select(
                    left_sidebar.selected_model(),
                    left_sidebar.selected_device(),
                )
                .map(Message::MainPage);
            let load_theme = main_page.load_theme().map(Message::MainPage);
            (
                Window {
                    output: output.clone(),
                    closing: false,
                    titlebar: titlebar::Titlebar::new(wait_for_theme),
                    left_sidebar: left_sidebar.clone(),
                    main_page,
                    theme_change: None,
                    screen: screen.clone(),
                    panels: panels.clone(),
                    panels_size: Size::new(size.width - BODY_PADDING, size.height),
                    height: size.height,
                    directory: directory.clone(),
                    gui_config: loaded_gui.clone(),
                    errors: errors.clone(),
                },
                Task::batch([load, load_theme]),
            )
        },
        move |window: &mut Window, message| {
            window.update(message, || shutdown_on_exit.clone().finish())
        },
        Window::view,
    )
    .title(Window::title)
    .window(window::Settings {
        size,
        min_size: Some(MIN_WINDOW_SIZE),
        position: window::Position::Centered,
        decorations: padnorm_platform::window::DECORATIONS,
        // Windows 原生标题栏由 DWM 扩展，客户区沿用窗口库的不透明设置。
        transparent: false,
        visible: false,
        exit_on_close_request: false,
        ..window::Settings::default()
    })
    .theme(Theme::Dark)
    .style(|window, _| {
        let palette = window.visible_palette();
        iced_controls::style::theme::Style {
            background_color: if padnorm_platform::window::CLIENT_TITLEBAR {
                Color::TRANSPARENT
            } else {
                palette.background
            },
            text_color: palette.text,
        }
    })
    .subscription(move |window| window.subscription(&shutdown))
    // SVG 使用栅格化抗锯齿，控件描边使用距离场抗锯齿，三角形引线启用 MSAA。
    .antialiasing(true)
    .run()
    .map_err(io::Error::other)?;
    receiver.try_recv().map_or(Ok(()), Err)
}

/// 轮询后台态，仅在翻转时发消息触发重绘。
fn background_subscription() -> Subscription<Message> {
    Subscription::run(|| {
        iced_controls::runtime::stream::channel(1, async move |mut output| {
            // 窗口最小化或系统报告前台忙碌时暂停动画，仅失焦时继续渲染。
            let background = || {
                padnorm_platform::window::minimized().is_some_and(|minimized| {
                    minimized || padnorm_platform::window::foreground_busy()
                })
            };
            let mut paused = background();
            set_background(paused);
            loop {
                tokio::time::sleep(Duration::from_millis(250)).await;
                let current = background();
                if current != paused {
                    paused = current;
                    set_background(current);
                    let _ = output.send(Message::BackgroundChanged).await;
                }
            }
        })
    })
}

fn gui_config_messages(directory: &Path) -> impl Stream<Item = Message> + use<> {
    let (reports, updates) = tokio::sync::mpsc::channel(1);
    let changes = reports.clone();
    let directory = directory.to_owned();
    let result = Background::Detached.run(move || {
        let path = GuiSettings::path_in(&directory);
        watch::text::<ChangeWatch>(
            &directory,
            Path::new(GUI_CONFIG_FILE),
            // 订阅取消或 Iced 退出后，接收端随消息流一起释放。
            || changes.is_closed(),
            |snapshot| {
                let config = snapshot
                    .and_then(|text| GuiSettings::parse_at(&path, text))
                    .map_err(|error| to_text(&error));
                if changes.blocking_send(Message::GuiConfig(config)).is_err() {
                    Refresh::Stop
                } else {
                    Refresh::Ready
                }
            },
        )
    });
    let watch = stream::once(async move {
        if let Err(error) = result.await {
            let _ = reports.send(Message::GuiConfig(Err(error))).await;
        }
    })
    .filter_map(|()| std::future::ready(None));
    let updates = stream::unfold(updates, |mut updates| async move {
        updates.recv().await.map(|message| (message, updates))
    });
    stream::select(updates, watch)
}

impl Window {
    fn visible_palette(&self) -> Palette {
        match &self.theme_change {
            Some(ThemeChange::Capturing(previous)) => **previous,
            _ => self.main_page.theme().palette(),
        }
    }

    fn title(&self) -> String {
        self.left_sidebar.selected_name().map_or_else(
            || APP_NAME.to_owned(),
            |name| format!("{name} - {APP_NAME}"),
        )
    }

    fn update<F>(&mut self, message: Message, wait_for_core: impl FnOnce() -> F) -> Task<Message>
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let generation = self.main_page.theme().generation();
        let previous = self.main_page.theme().palette();
        let task = match message {
            Message::Exit if !self.closing => {
                self.closing = true;
                stop_refreshes();
                let [left_width, main_width, right_width] = self.panels.widths(self.panels_size);
                let window = WindowLayout {
                    left_width,
                    main_width,
                    right_width,
                    height: self.height,
                };
                let wait_for_core = wait_for_core();
                let path = GuiSettings::path_in(&self.directory);
                let output = self.output.clone();
                #[expect(
                    clippy::disallowed_methods,
                    reason = "窗口关闭等待设备线程及布局保存完成"
                )]
                let shutdown = Task::future(async move {
                    wait_for_core.await;
                    save_window_layout(path, window, output).await;
                });
                // 先隐藏窗口，避免释放渲染表面时露出尚未销毁的原生窗口。
                window::latest()
                    .and_then(|id| window::set_mode(id, window::Mode::Hidden))
                    .chain(shutdown.discard())
                    .chain(iced_controls::runtime::exit())
            }
            Message::Exit => Task::none(),
            Message::ThemeFrame(captured, frame) => {
                if captured == generation && !self.closing {
                    self.theme_change = frame.map(ThemeChange::Revealing);
                }
                Task::none()
            }
            Message::MainPage(_)
            | Message::LeftSidebar(_)
            | Message::Display(_)
            | Message::GuiConfig(_)
            | Message::ToggleSidebar
            | Message::Titlebar(_)
                if self.closing =>
            {
                Task::none()
            }
            Message::MainPage(message) => self.main_page.update(message).map(Message::MainPage),
            Message::Display(events) => self.apply_display_events(events),
            Message::GuiConfig(result) if result != self.gui_config => {
                self.gui_config = result.clone();
                match result {
                    Ok(settings) => self.gui_settings_changed(&settings),
                    Err(error) => {
                        self.output.error(Category::Settings, error);
                        Task::none()
                    }
                }
            }
            Message::GuiConfig(_) => Task::none(),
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
            // 后台态翻转仅触发一次重绘，让流光据新状态停表或续播。
            Message::BackgroundChanged => Task::none(),
            Message::ToggleSidebar => {
                self.panels.toggle_sidebar(self.panels_size);
                Task::none()
            }
            Message::LeftSidebar(left::Message::Navigate(page)) => {
                self.main_page.navigate(page).map(Message::MainPage)
            }
            Message::LeftSidebar(left::Message::OpenRepository) => {
                let output = self.output.clone();
                super::task::background_task(
                    Background::Detached,
                    |_| {
                        padnorm_platform::dialogs::open_url("https://github.com/ICEcrysta1/PadNorm")
                    },
                    move |result| {
                        if let Err(error) = result {
                            output.error(Category::App, error);
                        }
                    },
                )
                .discard()
            }
            Message::LeftSidebar(message) => {
                let select = matches!(
                    message,
                    left::Message::Select(_) | left::Message::SetEnabled(..)
                );
                self.left_sidebar.update(message);
                if select {
                    self.main_page
                        .select(
                            self.left_sidebar.selected_model(),
                            self.left_sidebar.selected_device(),
                        )
                        .map(Message::MainPage)
                } else {
                    Task::none()
                }
            }
            Message::Titlebar(message) => match self.titlebar.update(previous, message) {
                Ok(task) => task.map(Message::Titlebar),
                Err(error) => {
                    let _ = self.errors.send(io::Error::other(error));
                    self.update(Message::Exit, wait_for_core)
                }
            },
        };
        let current = self.main_page.theme().generation();
        let next = self.main_page.theme().palette();
        let ready = self.titlebar.is_ready();
        let changed = next.revision() != previous.revision();
        if self.closing || (ready && current == generation && !changed) {
            return task;
        }
        let titlebar = self
            .titlebar
            .update_theme(
                next,
                self.main_page.theme_loading(),
                previous.background != next.background,
            )
            .map(Message::Titlebar);
        // 同一主题的更新直接进入视图，不打断正在回读或扩散的画面。
        if current == generation {
            return Task::batch([task, titlebar]);
        }
        if !ready || !changed || next.motion.theme_duration_ms == 0 {
            self.theme_change = None;
            return Task::batch([task, titlebar]);
        }
        // 回读完成前继续显示旧配色，避免新界面先闪现一帧。
        if !matches!(self.theme_change, Some(ThemeChange::Capturing(_))) {
            self.theme_change = Some(ThemeChange::Capturing(Box::new(previous)));
        }
        let capture = window::latest().then(move |id| match id {
            Some(id) => {
                window::screenshot(id).map(move |frame| Message::ThemeFrame(current, Some(frame)))
            }
            None => Task::done(Message::ThemeFrame(current, None)),
        });
        Task::batch([task, titlebar, capture])
    }

    fn gui_settings_changed(&mut self, settings: &GuiSettings) -> Task<Message> {
        let before = self.left_sidebar.selected_model();
        self.left_sidebar.set_debug(settings.debug);
        let task = self
            .main_page
            .gui_settings_changed(settings)
            .map(Message::MainPage);
        let current = self.left_sidebar.selected_model();
        if before == current {
            task
        } else {
            let selection = self
                .main_page
                .select(current, self.left_sidebar.selected_device())
                .map(Message::MainPage);
            Task::batch([task, selection])
        }
    }

    fn apply_display_events(&mut self, events: Vec<Event>) -> Task<Message> {
        let mut tasks = Vec::new();
        let mut devices = Vec::new();
        let mut remembered = None;
        let mut phases = None;
        let mut diagnostics = None;
        for event in events {
            match event {
                Event::Device(update) => devices.push(update),
                Event::RememberedDevices(current) => remembered = Some(current),
                Event::PluginPhases(current) => phases = Some(current),
                Event::PluginDiagnostics(current) => diagnostics = Some(current),
                Event::PluginRegistry(registry) => {
                    tasks.push(self.main_page.set_registry(registry).map(Message::MainPage))
                }
                Event::Settings(_) => {
                    tasks.push(self.main_page.settings_changed().map(Message::MainPage));
                }
                Event::Profile {
                    id,
                    revision,
                    started,
                    snapshot,
                } => tasks.push(
                    self.main_page
                        .update(main::Message::Catalog(catalog::Message::Synced(
                            id, revision, started, snapshot,
                        )))
                        .map(Message::MainPage),
                ),
                Event::Notification(_) | Event::Diagnostic { .. } => {}
            }
        }
        if !devices.is_empty() || remembered.is_some() || phases.is_some() || diagnostics.is_some()
        {
            let inventory_changed = self.left_sidebar.update_devices(devices.into_iter());
            if let Some(remembered) = remembered {
                self.left_sidebar.set_remembered_devices(remembered);
            }
            tasks.push(
                self.main_page
                    .status(self.left_sidebar.remembered_devices(), phases, diagnostics)
                    .map(Message::MainPage),
            );
            if inventory_changed {
                tasks.push(
                    self.main_page
                        .select(
                            self.left_sidebar.selected_model(),
                            self.left_sidebar.selected_device(),
                        )
                        .map(Message::MainPage),
                );
            }
        }
        Task::batch(tasks)
    }

    fn subscription(&self, shutdown: &Shutdown) -> Subscription<Message> {
        if self.closing {
            return Subscription::none();
        }
        // 关闭请求与停止信号共用保存布局后的退出路径。
        Subscription::batch([
            window::close_requests().map(|_| Message::Exit),
            self.titlebar.subscription().map(Message::Titlebar),
            iced_controls::runtime::time::every(Duration::from_millis(100))
                .with((self.screen.clone(), shutdown.clone()))
                .filter_map(|((screen, shutdown), _)| {
                    if shutdown.should_stop() {
                        return Some(Message::Exit);
                    }
                    let events = screen.drain();
                    (!events.is_empty()).then_some(Message::Display(events))
                }),
            background_subscription(),
            self.main_page.theme().subscription().map(|generation| {
                Message::MainPage(main::Message::Setting(setting::Message::RefreshTheme(
                    generation,
                )))
            }),
            Subscription::run_with(self.directory.clone(), |directory| {
                gui_config_messages(directory)
            }),
        ])
    }

    fn view(&self) -> Element<'_, Message> {
        let palette = self.visible_palette();
        let origin = Vector::new(0.0, self.titlebar.height);
        let body_padding = Padding::ZERO.right(BODY_PADDING).bottom(BODY_PADDING);
        let panels = responsive(move |mut size| {
            // 平铺器可能忽略窗口下限。此时保持原字号和分栏宽度，允许横向滚动。
            let overflow = size.width < MIN_PANELS_WIDTH;
            size.width = size.width.max(MIN_PANELS_WIDTH);
            let two_panel = matches!(
                self.main_page.active,
                main::Page::OtherConfig | main::Page::Setting
            );
            let state = if two_panel {
                &self.panels.merged
            } else {
                &self.panels.state
            };
            let min_size = MIN_LEFT_WIDTH.min(MIN_RIGHT_WIDTH);
            let regions = state.layout().pane_regions(PANE_SPACING, min_size, size);
            let dimensions = Style::from(palette).dimensions;
            let grid = pane_grid(state, |pane, panel, _| {
                // 下拉可覆盖同一面板的固定标题和页脚，不能越过面板内容边缘。
                let padding = match panel {
                    Panel::Left | Panel::Main => dimensions.list_padding,
                    Panel::Right => dimensions.property_padding,
                };
                let mut palette = palette;
                // 左栏隐藏时把外侧留白放在主区内部，分隔线与保存的栏宽不随显隐偏移。
                let inset = if matches!(panel, Panel::Main) && self.panels.left_split.is_none() {
                    BODY_PADDING
                } else {
                    0.0
                };
                let bounds = (regions[&pane] + origin).shrink(Padding::ZERO.left(inset));
                palette.select_menu_bounds = Some(bounds.shrink(padding));
                let content = match panel {
                    Panel::Left => self.left_sidebar.view(
                        palette,
                        self.main_page.active,
                        self.main_page.profiles(palette).map(Message::MainPage),
                        Message::LeftSidebar,
                    ),
                    Panel::Main => container(self.main_page.view(palette).map(Message::MainPage))
                        .padding(Padding::ZERO.left(inset))
                        .into(),
                    Panel::Right => Element::from(control_panel(
                        palette,
                        self.main_page.properties(palette),
                        palette.panel,
                    ))
                    .map(Message::MainPage),
                };
                pane_grid::Content::new(content)
            })
            .width(size.width)
            .spacing(PANE_SPACING)
            .min_size(min_size)
            .style(move |iced_theme| {
                let mut style = pane_grid::default(iced_theme);
                style.hovered_split.color = palette.drag_handle;
                style.picked_split.color = palette.drag_handle;
                style
            })
            .on_resize(4, move |event| Message::PanelsResized(event, size));
            let grid = sensor(grid).on_resize(Message::PanelsSizeChanged);
            if overflow {
                scrollable(grid).horizontal().into()
            } else {
                grid.into()
            }
        });
        let body = container(panels)
            .width(Fill)
            .height(Fill)
            .padding(body_padding)
            .style(move |_| container::background(palette.background));
        let titlebar = self.titlebar.view(
            palette,
            self.panels.left_split.is_some(),
            Message::ToggleSidebar,
            self.main_page
                .history()
                .map(|action| action.map(Message::MainPage)),
            Message::Titlebar,
        );
        let mut layers = stack![column![titlebar, body]];
        if let Some(ThemeChange::Revealing(frame)) = &self.theme_change {
            layers = layers.push(theme_reveal(
                frame,
                palette.theme_transition(),
                Message::ThemeFrame(self.main_page.theme().generation(), None),
            ));
        }
        sensor(layers).on_resize(Message::WindowSizeChanged).into()
    }
}

#[cfg(test)]
#[path = "../../tests/src/ui/window_test.rs"]
mod tests;
