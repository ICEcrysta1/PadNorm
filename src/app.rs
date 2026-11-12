//! 应用生命周期：启动窗口与设备线程，退出时等待设备资源释放。

/// 显示版本随程序嵌入，仅在首次使用时解析。
#[cfg(windows)]
pub(crate) fn version() -> &'static str {
    #[derive(serde::Deserialize)]
    struct Metadata {
        version: String,
    }

    static METADATA: std::sync::OnceLock<Metadata> = std::sync::OnceLock::new();
    &METADATA
        .get_or_init(|| {
            serde_saphyr::from_str(include_str!("../config/app.yaml"))
                .expect("内嵌 config/app.yaml 格式错误")
        })
        .version
}

/// 分派内部设备任务；正式应用的启动与退出错误通过原生对话框显示。
#[cfg(windows)]
pub fn run() -> std::io::Result<()> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MessageBoxW,
    };

    if crate::plugins::run_if_requested()? || crate::devices::run_guardian_if_requested()? {
        return Ok(());
    }
    let result = run_window();
    if let Err(error) = &result {
        let message: Vec<u16> = i18n!(app_error, error = error).encode_utf16().collect();
        let title: Vec<u16> = i18n!(app_error_title).encode_utf16().collect();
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

    use crate::mapping::Profile;
    use crate::{devices, mapping, settings, ui};

    crate::plugins::registry()?;
    let settings =
        settings::Settings::load().map_err(|error| io::Error::other(error.to_string()))?;
    crate::i18n::initialize(settings.language);
    let config_directory = settings::directory()?;
    let (mapping_sender, mapping_updates) = mpsc::channel();
    let profiles: Vec<_> = devices::gamepad::DEVICES
        .iter()
        .filter_map(|device| {
            match Profile::load_active(&config_directory, &settings, device) {
                Ok((_, profile)) => Some(mapping::DeviceProfile { device, profile }),
                Err(error) => {
                    // 某型号的错误不妨碍其它设备；修复后由配置监视线程恢复。
                    let _ = mapping_sender.send(mapping::Update::Error {
                        device: Some(device.id),
                        error: Some(error.to_string()),
                    });
                    None
                }
            }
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
        let watched_profiles = profiles.clone();
        scope.spawn(move || {
            mapping::watch(config_directory, watched_profiles, mapping_sender, || {
                STOP.load(Ordering::Relaxed)
            })
        });
        let device_wake = wake.clone();
        let worker = scope.spawn(move || -> io::Result<()> {
            let _stop_on_exit = StopOnDrop(device_wake.clone());
            // HID 句柄不跨线程移动；创建、逐报告转发与释放均在此线程完成。
            devices::run(
                command_receiver,
                status_sender,
                profiles,
                mapping_updates,
                || STOP.load(Ordering::Relaxed),
                device_wake,
            )
        });
        // 异常退出也先通知设备停止，再由作用域等待线程释放资源。
        let stop_on_exit = StopOnDrop(wake.clone());
        let window_result = ui::run(
            || STOP.load(Ordering::Relaxed),
            commands,
            statuses,
            &settings,
            wake,
        );
        drop(stop_on_exit);
        let device_result = worker
            .join()
            .map_err(|_| io::Error::other("设备线程异常退出"))?;
        device_result?;
        window_result
    })
}

/// 当前设备后端仅支持 Windows。
#[cfg(not(windows))]
pub fn run() -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "当前设备后端仅支持 Windows USB",
    ))
}
