//! 应用生命周期：启动窗口与设备线程，退出时等待设备资源释放。

/// 分派内部设备任务；正式应用的启动与退出错误通过原生对话框显示。
use crate::i18n::message;
#[cfg(windows)]
pub fn run() -> std::io::Result<()> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MessageBoxW,
    };

    crate::i18n::set_language(crate::settings::Language::default());
    if crate::plugins::run_if_requested()? || crate::mapping::gamepad::run_guardian_if_requested()?
    {
        return Ok(());
    }
    let result = crate::messages::with_consumer(run_window);
    if let Err(error) = &result {
        let message: Vec<u16> = message::app_error(&error).encode_utf16().collect();
        let title: Vec<u16> = message::app_error_title().encode_utf16().collect();
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                message.as_ptr(),
                title.as_ptr(),
                MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
            );
        }
    }
    result
}

#[cfg(windows)]
fn run_window() -> std::io::Result<()> {
    use std::{
        io,
        sync::{
            atomic::{AtomicBool, Ordering},
            mpsc,
        },
        thread,
    };

    use crate::settings::catalog::{DeviceProfile, load_active, watch};
    use crate::{mapping, settings, ui};

    let settings =
        settings::Settings::load().map_err(|error| io::Error::other(error.to_string()))?;
    crate::i18n::set_language(settings.language);
    // 插件扫描与逐设备加载互不依赖，并行推进，首屏不再串行等待两者。
    let scan = thread::spawn(|| crate::plugins::registry().map(|_| ()));
    let config_directory = settings::directory()?;
    let (mapping_sender, mapping_updates) = mpsc::channel();
    let loaded: Vec<_> = mapping::gamepad::device::models::DEVICES
        .iter()
        .filter_map(|device| {
            match load_active(&config_directory, &settings, device) {
                Ok(loaded) => Some(loaded),
                Err(error) => {
                    // 某型号的错误不妨碍其它设备；经 messages 报错，修复后由配置监视线程恢复。
                    crate::messages::error(crate::messages::Category::Mapping, error.to_string());
                    None
                }
            }
        })
        .collect();
    scan.join()
        .map_err(|_| io::Error::other(message::err_plugin_scan_panicked()))??;
    let profiles: Vec<_> = loaded
        .iter()
        .map(|entry| DeviceProfile {
            device: entry.device,
            profile: entry.profile.clone(),
        })
        .collect();
    static STOP: AtomicBool = AtomicBool::new(false);
    let wake = crate::plugins::runtime::Wake::new()?;
    struct StopOnDrop(crate::plugins::runtime::Wake);
    impl Drop for StopOnDrop {
        fn drop(&mut self) {
            STOP.store(true, Ordering::Relaxed);
            self.0.signal();
        }
    }
    thread::scope(|scope| {
        let (commands, command_receiver) = mpsc::channel();
        let (status_sender, statuses) = mpsc::channel();
        let (running, finished) = tokio::sync::watch::channel(());
        let device_wake = wake.clone();
        let worker = scope.spawn(move || -> io::Result<()> {
            let _running = running;
            thread::scope(|scope| {
                scope.spawn(move || {
                    watch(config_directory, loaded, mapping_sender, || {
                        STOP.load(Ordering::Relaxed)
                    })
                });
                let _stop_on_exit = StopOnDrop(device_wake.clone());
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

/// 当前设备后端仅支持 Windows。
#[cfg(not(windows))]
pub fn run() -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        message::err_windows_usb_required(),
    ))
}
