//! 应用生命周期：启动窗口与设备线程，退出时等待设备资源释放。

#[cfg(padnorm_desktop)]
use std::io;
use std::process::ExitCode;

#[cfg(padnorm_desktop)]
use padnorm_message::message;

#[cfg(padnorm_desktop)]
use crate::integrations::errors::to_text;
use crate::integrations::output::Event;
use crate::integrations::output::Output;
use crate::integrations::presentation;

pub fn run() -> ExitCode {
    presentation::set_language(crate::settings::system_language());
    let terminal = Output::new(presentation::present_terminal);
    #[cfg(padnorm_desktop)]
    {
        match run_internal(&terminal) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => run_desktop(),
            Err(error) => {
                terminal.emit(Event::Diagnostic {
                    language: None,
                    text: to_text(&error),
                });
                ExitCode::FAILURE
            }
        }
    }
    #[cfg(not(padnorm_desktop))]
    {
        terminal.emit(Event::Diagnostic {
            language: None,
            text: padnorm_message::message::err_desktop_backend_unavailable(),
        });
        ExitCode::FAILURE
    }
}

#[cfg(padnorm_desktop)]
fn run_desktop() -> ExitCode {
    let display = crate::ui::Display::new();
    display.output.connect();
    match display.with_notifications(|screen| run_window(&display.output, screen)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            display.output.emit(Event::AppFailure(to_text(&error)));
            ExitCode::FAILURE
        }
    }
}

#[cfg(padnorm_desktop)]
fn run_internal(output: &Output) -> io::Result<bool> {
    Ok(crate::plugins::run_if_requested(|language, text| {
        output.emit(Event::Diagnostic {
            language: Some(language),
            text: text.clone(),
        });
    })? || crate::mapping::gamepad::run_internal_task_if_requested()?)
}

#[cfg(padnorm_desktop)]
fn run_window(output: &Output, screen: crate::ui::Screen) -> io::Result<()> {
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use std::sync::atomic::AtomicU64;
    use std::sync::atomic::Ordering;
    use std::sync::mpsc;
    use std::thread;

    use crate::files::catalog::watch::CatalogWatch;
    use crate::mapping;
    use crate::settings;
    use crate::ui;

    let settings = settings::Settings::load()?;
    presentation::set_language(settings.language);
    let config_directory = crate::files::directory()?;
    let (mapping_sender, mapping_updates) = mpsc::channel();
    let revision = Arc::new(AtomicU64::new(0));
    let worker_revision = revision.clone();
    let worker_output = output.clone();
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
        let (running, finished) = tokio::sync::watch::channel(());
        let device_wake = wake.clone();
        let initial_settings = settings.clone();
        let worker = scope.spawn(move || -> io::Result<()> {
            let _running = running;
            let stop_on_exit = StopOnDrop(device_wake.clone());
            let catalog = CatalogWatch::load(
                config_directory,
                initial_settings,
                &worker_output,
                &worker_revision,
            );
            if STOP.load(Ordering::Relaxed) {
                return Ok(());
            }
            let profiles = catalog.initial_profiles();
            thread::scope(|scope| {
                let _stop_on_exit = stop_on_exit;
                let catalog_output = worker_output.clone();
                scope.spawn(move || {
                    catalog.run(mapping_sender, catalog_output, worker_revision, || {
                        STOP.load(Ordering::Relaxed)
                    })
                });
                // 设备会话的创建、转发与释放均在此线程完成。
                mapping::gamepad::run(
                    command_receiver,
                    worker_output,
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
            screen,
            &settings,
            revision,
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
