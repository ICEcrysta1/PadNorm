//! 窗口生命周期、事件分发与主题切换。

use std::future::Future;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;
use std::time::Instant;

use fs_kit::watch;
use fs_kit::watch::Refresh;
use iced_controls::runtime::Subscription;
use iced_controls::runtime::Task;
use iced_controls::runtime::futures::Stream;
use iced_controls::runtime::futures::StreamExt;
use iced_controls::runtime::futures::stream;
use iced_controls::runtime::window;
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

use super::layout;
use super::layout::Layout;
use super::layout::MIN_WINDOW_SIZE;
use super::sidebar;
use crate::ui::app::Screen;
use crate::ui::app::background_subscription;
use crate::ui::app::configuration::GUI_CONFIG_FILE;
use crate::ui::app::configuration::GuiSettings;
use crate::ui::app::configuration::WindowLayout;
use crate::ui::app::theme::Palette;
use crate::ui::pages;
use crate::ui::titlebar;

pub(super) struct Window {
    output: Output,
    closing: bool,
    pub(super) titlebar: titlebar::Titlebar,
    pub(super) sidebar: sidebar::Sidebar,
    pub(super) pages: pages::Pages,
    pub(super) theme_change: Option<ThemeChange>,
    screen: Screen,
    pub(super) layout: Layout,
    directory: PathBuf,
    gui_config: Result<GuiSettings, Text>,
    errors: mpsc::Sender<io::Error>,
}

pub(super) enum ThemeChange {
    Capturing(Box<Palette>),
    Revealing(window::Screenshot),
}

async fn save_window_layout(path: PathBuf, window: WindowLayout, output: Output) {
    let _ = Background::Save(Category::App, output)
        .run(move || {
            GuiSettings::update_at(&path, |settings| {
                settings.window = layout::clamp_widths(window);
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
pub(super) enum Message {
    Exit,
    ThemeFrame(u64, Option<window::Screenshot>),
    Titlebar(titlebar::Message),
    ToggleSidebar,
    SidebarFrame(Instant),
    Sidebar(sidebar::Message),
    Pages(pages::Message),
    Display(Vec<Event>),
    GuiConfig(Result<GuiSettings, Text>),
    Layout(layout::Message),
    BackgroundChanged,
}

pub(in crate::ui) fn run(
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
    let sidebar = sidebar::Sidebar::new(commands.clone(), gui.debug, shutdown.wake.clone());
    let pages = pages::Pages::new(
        directory.clone(),
        commands,
        shutdown.wake.clone(),
        settings,
        &gui,
        revision,
        output,
    );
    let layout = Layout::new(gui.window);
    let size = layout.size();
    let wait_for_theme = gui.theme.is_some();
    let output = output.clone();
    let shutdown_on_exit = shutdown.clone();
    iced_controls::runtime::application(
        move || {
            let mut pages = pages.clone();
            let load = pages
                .select(sidebar.selected_model(), sidebar.selected_device())
                .map(Message::Pages);
            let load_theme = pages.load_theme().map(Message::Pages);
            (
                Window {
                    output: output.clone(),
                    closing: false,
                    titlebar: titlebar::Titlebar::new(wait_for_theme),
                    sidebar: sidebar.clone(),
                    pages,
                    theme_change: None,
                    screen: screen.clone(),
                    layout: layout.clone(),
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
        visible: false,
        exit_on_close_request: false,
        ..window::Settings::default()
    })
    .theme(Theme::Dark)
    .style(|window, _| {
        let palette = window.visible_palette();
        iced_controls::style::theme::Style {
            background_color: palette.background,
            text_color: palette.secondary,
        }
    })
    .subscription(move |window| window.subscription(&shutdown))
    // SVG 使用栅格化抗锯齿，控件描边使用距离场抗锯齿，三角形引线启用 MSAA。
    .antialiasing(true)
    .run()
    .map_err(io::Error::other)?;
    receiver.try_recv().map_or(Ok(()), Err)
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
    pub(super) fn visible_palette(&self) -> Palette {
        match &self.theme_change {
            Some(ThemeChange::Capturing(previous)) => **previous,
            _ => self.pages.theme().palette(),
        }
    }

    fn title(&self) -> String {
        self.sidebar.selected_name().map_or_else(
            || APP_NAME.to_owned(),
            |name| format!("{name} - {APP_NAME}"),
        )
    }

    fn update<F>(&mut self, message: Message, wait_for_core: impl FnOnce() -> F) -> Task<Message>
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let generation = self.pages.theme().generation();
        let previous = self.pages.theme().palette();
        let task = match message {
            Message::Exit if !self.closing => {
                self.closing = true;
                stop_refreshes();
                let window = self.layout.saved();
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
            Message::Pages(_)
            | Message::Sidebar(_)
            | Message::Display(_)
            | Message::GuiConfig(_)
            | Message::ToggleSidebar
            | Message::SidebarFrame(_)
            | Message::Titlebar(_)
                if self.closing =>
            {
                Task::none()
            }
            Message::Pages(message) => self.pages.update(message).map(Message::Pages),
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
            Message::Layout(message) => {
                self.layout.update(message);
                Task::none()
            }
            // 后台态翻转仅触发一次重绘，让流光据新状态停表或续播。
            Message::BackgroundChanged => Task::none(),
            Message::ToggleSidebar => {
                self.layout
                    .toggle_sidebar(Instant::now(), Style::from(previous).collapse_transition);
                Task::none()
            }
            Message::SidebarFrame(now) => {
                self.layout
                    .advance_sidebar(now, Style::from(previous).collapse_transition);
                Task::none()
            }
            Message::Sidebar(sidebar::Message::Navigate(page)) => {
                self.pages.navigate(page).map(Message::Pages)
            }
            Message::Sidebar(sidebar::Message::OpenRepository) => {
                let output = self.output.clone();
                crate::ui::app::task::background_task(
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
            Message::Sidebar(message) => {
                let select = matches!(
                    message,
                    sidebar::Message::Select(_) | sidebar::Message::SetEnabled(..)
                );
                self.sidebar.update(message);
                if select {
                    self.pages
                        .select(
                            self.sidebar.selected_model(),
                            self.sidebar.selected_device(),
                        )
                        .map(Message::Pages)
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
        let current = self.pages.theme().generation();
        let next = self.pages.theme().palette();
        let ready = self.titlebar.is_ready();
        let changed = next.revision() != previous.revision();
        if self.closing || (ready && current == generation && !changed) {
            return task;
        }
        let titlebar = self
            .titlebar
            .update_theme(
                next,
                self.pages.theme_loading(),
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
        let before = self.sidebar.selected_model();
        self.sidebar.set_debug(settings.debug);
        let task = self
            .pages
            .gui_settings_changed(settings)
            .map(Message::Pages);
        let current = self.sidebar.selected_model();
        if before == current {
            task
        } else {
            let selection = self
                .pages
                .select(current, self.sidebar.selected_device())
                .map(Message::Pages);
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
                    tasks.push(self.pages.set_registry(registry).map(Message::Pages))
                }
                Event::Settings(_) => {
                    tasks.push(self.pages.settings_changed().map(Message::Pages));
                }
                Event::Profile {
                    id,
                    revision,
                    started,
                    snapshot,
                } => tasks.push(
                    self.pages
                        .sync_profile(id, revision, started, snapshot)
                        .map(Message::Pages),
                ),
                Event::Notification(_) | Event::Diagnostic { .. } => {}
            }
        }
        if !devices.is_empty() || remembered.is_some() || phases.is_some() || diagnostics.is_some()
        {
            let inventory_changed = self.sidebar.update_devices(devices.into_iter());
            if let Some(remembered) = remembered {
                self.sidebar.set_remembered_devices(remembered);
            }
            tasks.push(
                self.pages
                    .status(self.sidebar.remembered_devices(), phases, diagnostics)
                    .map(Message::Pages),
            );
            if inventory_changed {
                tasks.push(
                    self.pages
                        .select(
                            self.sidebar.selected_model(),
                            self.sidebar.selected_device(),
                        )
                        .map(Message::Pages),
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
            crate::ui::workspace::edit_finished().map(|()| Message::Pages(pages::Message::EndEdit)),
            self.titlebar.subscription().map(Message::Titlebar),
            if self.layout.sidebar_moving() {
                window::frames().map(Message::SidebarFrame)
            } else {
                Subscription::none()
            },
            iced_controls::runtime::time::every(Duration::from_millis(100))
                .with((self.screen.clone(), shutdown.clone()))
                .filter_map(|((screen, shutdown), _)| {
                    if shutdown.should_stop() {
                        return Some(Message::Exit);
                    }
                    let events = screen.drain();
                    (!events.is_empty()).then_some(Message::Display(events))
                }),
            background_subscription().map(|()| Message::BackgroundChanged),
            self.pages.theme_subscription().map(Message::Pages),
            Subscription::run_with(self.directory.clone(), |directory| {
                gui_config_messages(directory)
            }),
        ])
    }
}

#[cfg(test)]
#[path = "../../../tests/src/ui/window/state_test.rs"]
mod tests;
