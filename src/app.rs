//! 应用生命周期：启动窗口与设备线程，退出时等待设备资源释放。

use std::io;

use padnorm_message::message;
use padnorm_platform::notification;

use crate::integrations::presentation;

type DesktopEntry = fn() -> io::Result<()>;

pub fn run() -> io::Result<()> {
    presentation::set_language(crate::settings::system_language());
    crate::messages::set_diagnostic_sink(presentation::trace);
    let Some(run_window) = prepare()? else {
        return Ok(());
    };
    let result = crate::messages::with_consumer(run_window, presentation::display_notifications);
    if let Err(error) = &result {
        notification::show(
            &padnorm_i18n::render(&message::app_error(&crate::integrations::errors::to_text(
                error,
            ))),
            padnorm_i18n::message::app_error_title(),
            notification::Level::Error,
        );
    }
    result
}

/// 将应用入口的错误交给命令行诊断出口。
pub fn report_error(error: &io::Error) {
    presentation::trace(&crate::integrations::errors::to_text(error));
}

/// 处理内部任务，正式启动时返回桌面入口。
#[cfg(padnorm_desktop)]
fn prepare() -> io::Result<Option<DesktopEntry>> {
    let internal = crate::plugins::run_if_requested(|language, text| {
        notification::diagnostic(padnorm_i18n::render_in(language, text));
    })? || crate::mapping::gamepad::run_internal_task_if_requested()?;
    Ok((!internal).then_some(run_window))
}

#[cfg(padnorm_desktop)]
fn run_window() -> std::io::Result<()> {
    use std::io;
    use std::sync::atomic::AtomicBool;
    use std::sync::atomic::Ordering;
    use std::sync::mpsc;
    use std::thread;

    use crate::files::catalog::watch::CatalogFeed;
    use crate::files::catalog::watch::CatalogWatch;
    use crate::mapping;
    use crate::settings;
    use crate::ui;

    let settings = settings::Settings::load()?;
    presentation::set_language(settings.language);
    let config_directory = crate::files::directory()?;
    let (mapping_sender, mapping_updates) = mpsc::channel();
    let (observations, catalog_feed) = CatalogFeed::channel();
    let revision = catalog_feed.revision.clone();
    static STOP: AtomicBool = AtomicBool::new(false);
    let wake = padnorm_platform::wait::Wake::new()?;
    struct StopOnDrop(padnorm_platform::wait::Wake);
    impl Drop for StopOnDrop {
        fn drop(&mut self) {
            STOP.store(true, Ordering::Relaxed);
            self.0.signal();
        }
    }
    thread::scope(|scope| {
        let (commands, command_receiver) = mpsc::channel();
        let (status_sender, statuses) = tokio::sync::mpsc::unbounded_channel();
        let (running, finished) = tokio::sync::watch::channel(());
        let device_wake = wake.clone();
        let initial_settings = settings.clone();
        let worker = scope.spawn(move || -> io::Result<()> {
            let _running = running;
            let stop_on_exit = StopOnDrop(device_wake.clone());
            let catalog =
                CatalogWatch::load(config_directory, initial_settings, &observations, &revision);
            if STOP.load(Ordering::Relaxed) {
                return Ok(());
            }
            let profiles = catalog.initial_profiles();
            thread::scope(|scope| {
                let _stop_on_exit = stop_on_exit;
                scope.spawn(move || {
                    catalog.run(mapping_sender, observations, revision, || {
                        STOP.load(Ordering::Relaxed)
                    })
                });
                // 设备会话的创建、转发与释放均在此线程完成。
                mapping::gamepad::run(
                    command_receiver,
                    status_sender,
                    profiles,
                    mapping_updates,
                    || STOP.load(Ordering::Relaxed),
                    device_wake,
                )
            })
        });
        // 异常退出也先通知设备停止，再由作用域等待线程释放资源。
        let stop_on_exit = StopOnDrop(wake.clone());
        let window_result = ui::run(
            || STOP.load(Ordering::Relaxed),
            commands,
            statuses,
            &settings,
            catalog_feed,
            ui::Shutdown {
                request: || STOP.store(true, Ordering::Relaxed),
                wake,
                finished,
            },
        );
        drop(stop_on_exit);
        let device_result = worker
            .join()
            .map_err(|_| io::Error::other(message::err_device_thread_panicked()))?;
        device_result?;
        window_result
    })
}

#[cfg(not(padnorm_desktop))]
fn prepare() -> io::Result<Option<DesktopEntry>> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        message::err_desktop_backend_unavailable(),
    ))
}
