//! 应用窗口的布局和窗口生命周期，不负责设备转发。

use crate::i18n::message;
mod catalog;
mod controls;
mod left_sidebar;
mod main_page;
mod pages;
mod right_sidebar;
mod theme;
mod titlebar;

use std::io;
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::Duration;

use iced::Color;
use iced::Element;
use iced::Fill;
use iced::Padding;
use iced::Size;
use iced::Subscription;
use iced::Task;
use iced::Theme;
use iced::futures::SinkExt;
use iced::futures::StreamExt;
use iced::widget::column;
use iced::widget::container;
use iced::widget::pane_grid;
use iced::widget::responsive;
use iced::widget::sensor;
use iced::window;

use crate::mapping::gamepad::StatusUpdate;
use crate::settings::MIN_LEFT_WIDTH;
use crate::settings::MIN_MAIN_WIDTH;
use crate::settings::MIN_RIGHT_WIDTH;
use crate::settings::Settings;
use crate::settings::WindowLayout;
use crate::settings::file::Background;
use crate::settings::file::stop_refreshes;
use crate::settings::file::wait_for_saves;

#[expect(
    clippy::disallowed_methods,
    reason = "界面后台任务共用有序的进度和完成消息流"
)]
fn background_task<T: Send + 'static, Message: Send + 'static>(
    policy: Background,
    work: impl FnOnce(&(dyn Fn(Message) + Sync)) -> io::Result<T> + Send + 'static,
    done: impl FnOnce(Result<T, String>) -> Message + Send + 'static,
) -> Task<Message> {
    Task::stream(background_messages(policy, work, done))
}

fn background_messages<T: Send + 'static, Message: Send + 'static>(
    policy: Background,
    work: impl FnOnce(&(dyn Fn(Message) + Sync)) -> io::Result<T> + Send + 'static,
    done: impl FnOnce(Result<T, String>) -> Message + Send + 'static,
) -> impl iced::futures::Stream<Item = Message> {
    use iced::futures::stream;
    let (completion, updates) = tokio::sync::mpsc::channel(16);
    let progress = completion.clone();
    let result = policy.run(move || {
        work(&|message| {
            let _ = progress.blocking_send(message);
        })
    });
    let updates = stream::unfold(updates, |mut updates| async move {
        updates.recv().await.map(|message| (message, updates))
    });
    let run = stream::once(async move {
        // 后台工作返回时进度均已入队，完成消息只追加到同一条有界队列。
        let _ = completion.send(done(result.await)).await;
    })
    .filter_map(|()| std::future::ready(None));
    stream::select(updates, run)
}

/// 每个可独立运行的界面操作占一个槽位，直至完成消息在界面线程被接收。
#[derive(Clone, Copy, Default)]
enum Operation<Kind = ()> {
    #[default]
    Idle,
    Running(Kind),
}

impl<Kind> Operation<Kind> {
    fn running(&self) -> bool {
        self.active().is_some()
    }

    fn active(&self) -> Option<&Kind> {
        match self {
            Self::Idle => None,
            Self::Running(kind) => Some(kind),
        }
    }

    fn run<Message>(&mut self, kind: Kind, task: impl FnOnce() -> Task<Message>) -> Task<Message> {
        if self.running() {
            return Task::none();
        }
        *self = Self::Running(kind);
        task()
    }

    fn finish(&mut self) {
        *self = Self::Idle;
    }
}

fn next_retry_delay(delay: Duration) -> Duration {
    (delay * 2).clamp(Duration::from_secs(1), Duration::from_secs(30))
}

const BODY_PADDING: f32 = 8.0;
const PANE_SPACING: f32 = 8.0;
const MIN_WINDOW_SIZE: Size = Size::new(
    MIN_LEFT_WIDTH + MIN_MAIN_WIDTH + MIN_RIGHT_WIDTH + 2.0 * PANE_SPACING + 2.0 * BODY_PADDING,
    720.0,
);

// 后台态（最小化或前台全屏）由轮询更新，流光据此停表；并排可见失焦不算后台。
// 奇偶即后台态（偶前台/奇后台），数值本身是翻转代数；标志与代数同在一个原子量，
// 绘制线程一次读取即得一致快照，不会撞上「标志已翻转、代数尚未递增」的中间态。
static BACKGROUND: AtomicU64 = AtomicU64::new(0);

/// 一次读取返回（翻转代数, 是否后台），两者来自同一原子快照。
pub(crate) fn background_state() -> (u64, bool) {
    let value = BACKGROUND.load(Ordering::Relaxed);
    (value, value & 1 == 1)
}

pub(crate) fn set_background(paused: bool) {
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
    shutdown: Shutdown,
    closing: bool,
    titlebar: titlebar::Titlebar,
    left_sidebar: left_sidebar::Sidebar,
    main_page: main_page::MainPage,
    panels: Panels,
    panels_size: Size,
    height: f32,
    settings_path: PathBuf,
    errors: mpsc::Sender<io::Error>,
}

#[derive(Clone)]
pub(crate) struct Shutdown {
    pub(crate) request: fn(),
    pub(crate) wake: crate::plugins::runtime::Wake,
    pub(crate) finished: tokio::sync::watch::Receiver<()>,
}

impl Shutdown {
    async fn finish(mut self, path: PathBuf, window: WindowLayout) {
        // 插件保存可能依赖设备线程确认；设备退出前又可能投递插件使用记录。
        wait_for_saves().await;
        (self.request)();
        self.wake.signal();
        let _ = self.finished.changed().await;
        wait_for_saves().await;
        let _ = Background::Save(crate::messages::Category::App)
            .run(move || {
                Settings::save_window_at(&path, window)
                    .map_err(|error| io::Error::other(message::err_ui_save_layout(&error)))
            })
            .await;
    }
}

#[derive(Debug, Clone)]
enum Message {
    Exit,
    Titlebar(titlebar::Message),
    LeftSidebar(left_sidebar::Message),
    MainPage(main_page::Message),
    SettingsChanged(std::sync::Arc<Settings>),
    PanelsResized(pane_grid::ResizeEvent, Size),
    PanelsSizeChanged(Size),
    WindowSizeChanged(Size),
    BackgroundChanged,
}

pub(crate) fn run(
    should_stop: fn() -> bool,
    commands: mpsc::Sender<crate::mapping::gamepad::Command>,
    statuses: tokio::sync::mpsc::UnboundedReceiver<StatusUpdate>,
    settings: &Settings,
    catalog_feed: crate::settings::catalog::CatalogFeed,
    shutdown: Shutdown,
) -> io::Result<()> {
    let (errors, receiver) = mpsc::channel();
    let left_sidebar = left_sidebar::Sidebar::new(
        commands.clone(),
        statuses,
        settings.debug,
        shutdown.wake.clone(),
    );
    let directory = crate::settings::directory()?;
    let settings_path = directory.join("settings.yaml");
    let main_page = main_page::MainPage::new(
        directory,
        commands,
        shutdown.wake.clone(),
        settings.repositories.clone(),
        settings.restore_mapping,
        settings.theme.clone(),
        catalog_feed,
    );
    let panels = Panels::new(settings.window);
    let size = Panels::window_size(settings.window);
    let wait_for_theme = settings.theme.is_some();
    iced::application(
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
                    should_stop,
                    shutdown: shutdown.clone(),
                    closing: false,
                    titlebar: titlebar::Titlebar::new(wait_for_theme),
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
    .title(crate::i18n::APP_NAME)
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
    .style(|window, _| iced::theme::Style {
        background_color: Color::TRANSPARENT,
        text_color: window.main_page.palette().text,
    })
    .subscription(Window::subscription)
    // SVG 使用栅格化抗锯齿，控件描边使用距离场抗锯齿，三角形引线启用 MSAA。
    .antialiasing(true)
    .run()
    .map_err(io::Error::other)?;
    receiver.try_recv().map_or(Ok(()), Err)
}

/// 轮询后台态，仅在翻转时发消息触发重绘，空转不重建 view（与插件页代数轮询一致）。
fn background_subscription() -> Subscription<Message> {
    Subscription::run(|| {
        iced::stream::channel(1, async move |mut output| {
            let mut paused = titlebar::background();
            set_background(paused);
            loop {
                tokio::time::sleep(Duration::from_millis(250)).await;
                let current = titlebar::background();
                if current != paused {
                    paused = current;
                    set_background(current);
                    let _ = output.send(Message::BackgroundChanged).await;
                }
            }
        })
    })
}

impl Window {
    fn update(&mut self, message: Message) -> Task<Message> {
        let palette = self.main_page.palette();
        match message {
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
                #[expect(
                    clippy::disallowed_methods,
                    reason = "窗口关闭等待设备线程及布局保存完成"
                )]
                let shutdown = Task::future(
                    self.shutdown
                        .clone()
                        .finish(self.settings_path.clone(), window),
                );
                // 先隐藏窗口，避免释放渲染表面时露出尚未销毁的原生窗口。
                window::latest()
                    .and_then(|id| window::set_mode(id, window::Mode::Hidden))
                    .chain(shutdown.discard())
                    .chain(iced::exit())
            }
            Message::Exit => Task::none(),
            Message::MainPage(_)
            | Message::LeftSidebar(_)
            | Message::SettingsChanged(_)
            | Message::Titlebar(_)
                if self.closing =>
            {
                Task::none()
            }
            Message::MainPage(message) => {
                let task = self.main_page.update(message).map(Message::MainPage);
                let next = self.main_page.palette();
                let theme_task = self
                    .titlebar
                    .update_theme(
                        next,
                        self.main_page.theme_loading(),
                        palette.background != next.background,
                    )
                    .map(Message::Titlebar);
                Task::batch([task, theme_task])
            }
            Message::SettingsChanged(settings) => {
                let before = self.left_sidebar.selected_model();
                self.left_sidebar.set_debug(settings.debug);
                let task = self.main_page.settings_changed().map(Message::MainPage);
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
            Message::LeftSidebar(left_sidebar::Message::Status(updates)) => {
                let mut remembered = None;
                let mut phases = None;
                let mut diagnostics = None;
                let inventory_changed =
                    self.left_sidebar
                        .update_devices(updates.into_iter().filter_map(|update| {
                            match update {
                                StatusUpdate::Device(update) => return Some(update),
                                StatusUpdate::RememberedDevices(devices) => {
                                    remembered = Some(devices)
                                }
                                StatusUpdate::PluginPhases(current) => phases = Some(current),
                                StatusUpdate::PluginDiagnostics(current) => {
                                    diagnostics = Some(current)
                                }
                            }
                            None
                        }));
                if let Some(devices) = remembered {
                    self.left_sidebar.set_remembered_devices(devices);
                }
                let status = self
                    .main_page
                    .status(self.left_sidebar.remembered_devices(), phases, diagnostics)
                    .map(Message::MainPage);
                let selection = if inventory_changed {
                    self.main_page
                        .select(
                            self.left_sidebar.selected_model(),
                            self.left_sidebar.selected_device(),
                        )
                        .map(Message::MainPage)
                } else {
                    Task::none()
                };
                Task::batch([status, selection])
            }
            Message::LeftSidebar(message) => {
                let navigation = if let left_sidebar::Message::Navigate(page) = &message {
                    self.main_page.navigate(*page).map(Message::MainPage)
                } else {
                    Task::none()
                };
                self.left_sidebar.update(message);
                let selection = self
                    .main_page
                    .select(
                        self.left_sidebar.selected_model(),
                        self.left_sidebar.selected_device(),
                    )
                    .map(Message::MainPage);
                Task::batch([navigation, selection])
            }
            Message::Titlebar(message) => match self.titlebar.update(palette, message) {
                Ok(task) => task.map(Message::Titlebar),
                Err(error) => {
                    let _ = self.errors.send(io::Error::other(error));
                    self.update(Message::Exit)
                }
            },
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        if self.closing {
            return Subscription::none();
        }
        // 关闭请求与停止信号共用保存布局后的退出路径。
        Subscription::batch([
            window::close_requests().map(|_| Message::Exit),
            self.titlebar.subscription().map(Message::Titlebar),
            self.left_sidebar.subscription().map(Message::LeftSidebar),
            self.main_page.subscription().map(Message::MainPage),
            self.main_page.observations().map(|event| match event {
                catalog::Observed::Settings(settings) => Message::SettingsChanged(settings),
                catalog::Observed::Profile(message) => {
                    Message::MainPage(main_page::Message::Catalog(message))
                }
            }),
            iced::time::every(Duration::from_millis(100))
                .with(self.should_stop)
                .filter_map(|(should_stop, _)| should_stop().then_some(Message::Exit)),
            background_subscription(),
        ])
    }

    fn view(&self) -> Element<'_, Message> {
        let palette = self.main_page.palette();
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
                        palette,
                        self.main_page.active,
                        self.main_page.profiles().map(Message::MainPage),
                        Message::LeftSidebar,
                    ),
                    Panel::Main => self.main_page.view().map(Message::MainPage),
                    Panel::Right => right_sidebar::view(palette, self.main_page.properties())
                        .map(Message::MainPage),
                };
                pane_grid::Content::new(content)
            })
            .spacing(PANE_SPACING)
            .min_size(MIN_LEFT_WIDTH.min(MIN_RIGHT_WIDTH))
            .style(move |iced_theme| {
                let mut style = pane_grid::default(iced_theme);
                style.hovered_split.color = palette.drag_handle;
                style.picked_split.color = palette.drag_handle;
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
            .style(move |_| container::background(palette.background));
        sensor(column![
            self.titlebar.view(palette).map(Message::Titlebar),
            body
        ])
        .on_resize(Message::WindowSizeChanged)
        .into()
    }
}

#[cfg(test)]
#[path = "../../tests/src/ui/mod_test.rs"]
mod tests;
