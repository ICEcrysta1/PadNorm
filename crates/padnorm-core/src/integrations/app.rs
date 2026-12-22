//! 核心运行生命周期：分派内部任务，启动设备与配置线程，退出时等待资源释放。

use std::hash::Hash;
use std::hash::Hasher;
use std::io;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::thread;

use padnorm_message::message;
use padnorm_platform::wait::Wake;

use crate::files::background::Background;
use crate::files::background::wait_for_saves;
use crate::files::watch::CatalogWatch;
use crate::integrations::output::Output;
use crate::mapping;
pub use crate::mapping::gamepad::Command;
pub use crate::mapping::gamepad::DeviceError;
use crate::settings;
use crate::settings::Settings;

/// 前端运行期间用于发送操作、读取初始设置并协调停止的句柄。
pub struct Session<'a> {
    pub settings: &'a Settings,
    pub commands: mpsc::Sender<Command>,
    pub revision: Arc<AtomicU64>,
    pub shutdown: Shutdown,
}

#[derive(Clone)]
pub struct Shutdown {
    pub(crate) stop: Arc<AtomicBool>,
    pub wake: Wake,
    pub finished: tokio::sync::watch::Receiver<()>,
}

impl Shutdown {
    pub fn should_stop(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    pub fn request(&self) {
        self.stop.store(true, Ordering::Relaxed);
        self.wake.signal();
    }

    fn request_after_saves(&self) {
        // 插件保存可能需要尚在运行的设备线程确认。
        wait_for_saves();
        self.request();
    }

    pub async fn finish(mut self) {
        let shutdown = self.clone();
        let _ = Background::Detached
            .run(move || {
                shutdown.request_after_saves();
                Ok(())
            })
            .await;
        let _ = self.finished.changed().await;
        let _ = Background::Detached
            .run(|| {
                // 设备停止前仍可能登记最后一批插件使用记录。
                wait_for_saves();
                Ok(())
            })
            .await;
    }
}

impl Hash for Shutdown {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.stop).hash(state);
    }
}

/// 子进程使用同一可执行文件，需要先分派内部任务。诊断发往传入的出口。
pub fn run_internal(output: &Output) -> io::Result<bool> {
    settings::set_language(settings::system_language());
    Ok(crate::plugins::run_if_requested(output)?
        || crate::mapping::gamepad::run_internal_task_if_requested(output)?)
}

/// 在当前线程运行宿主提供的前端，返回前停止核心线程并等后台保存完成。
pub fn run(
    output: &Output,
    settings: &Settings,
    frontend: impl FnOnce(Session<'_>) -> io::Result<()>,
) -> io::Result<()> {
    settings::set_language(settings.language);
    let config_directory = crate::files::directory()?;
    let (mapping_sender, mapping_updates) = mpsc::channel();
    let revision = Arc::new(AtomicU64::new(0));
    let worker_revision = revision.clone();
    let worker_output = output.clone();
    let wake = Wake::new()?;
    struct StopOnDrop(Shutdown);
    impl Drop for StopOnDrop {
        fn drop(&mut self) {
            self.0.request();
        }
    }
    thread::scope(|scope| {
        let (commands, command_receiver) = mpsc::channel();
        let (running, finished) = tokio::sync::watch::channel(());
        let shutdown = Shutdown {
            stop: Arc::default(),
            wake,
            finished,
        };
        let device_shutdown = shutdown.clone();
        let initial_settings = settings.clone();
        let worker = scope.spawn(move || -> io::Result<()> {
            let _running = running;
            let stop_on_exit = StopOnDrop(device_shutdown.clone());
            let catalog = CatalogWatch::load(
                config_directory,
                initial_settings,
                &worker_output,
                &worker_revision,
            );
            if device_shutdown.should_stop() {
                return Ok(());
            }
            crate::plugins::publish_current(&worker_output)?;
            let plugin_directory = crate::plugins::directory()?;
            let profiles = catalog.initial_profiles();
            thread::scope(|scope| {
                let _stop_on_exit = stop_on_exit;
                let catalog_output = worker_output.clone();
                let catalog_shutdown = device_shutdown.clone();
                scope.spawn(move || {
                    let offline =
                        plugin_directory.join(crate::plugins::PluginSource::Offline.folder());
                    catalog.run(
                        mapping_sender,
                        &catalog_output,
                        &worker_revision,
                        &offline,
                        || {
                            crate::plugins::manager::refresh_offline(
                                &plugin_directory,
                                &catalog_shutdown.wake,
                                &catalog_output,
                            )
                        },
                        || catalog_shutdown.should_stop(),
                    )
                });
                // 设备会话的创建、转发与释放均在此线程完成。
                mapping::gamepad::run(
                    command_receiver,
                    worker_output,
                    profiles,
                    mapping_updates,
                    || device_shutdown.should_stop(),
                    device_shutdown.wake.clone(),
                )
            })
        });
        // 异常退出也先通知设备停止，再由作用域等待线程释放资源。
        let _stop_on_exit = StopOnDrop(shutdown.clone());
        let frontend_result = frontend(Session {
            settings,
            commands,
            revision,
            shutdown: shutdown.clone(),
        });
        shutdown.request_after_saves();
        let device_result = worker.join();
        wait_for_saves();
        device_result.map_err(|_| io::Error::other(message::err_device_thread_panicked()))??;
        frontend_result
    })
}

#[cfg(test)]
#[path = "../../tests/src/integrations/app_test.rs"]
mod tests;
