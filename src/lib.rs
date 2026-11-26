//! 应用、设备、映射与统一设置。

#[path = "i18n/i18n.rs"]
mod i18n;

#[path = "ui/assets/mod.rs"]
mod assets;

pub mod app;
pub mod mapping;
pub mod messages;
mod paths;
pub mod plugins;
pub mod settings;

#[cfg(windows)]
mod ui;

#[derive(Debug)]
enum Cleanup {
    FileWrite,
    ProfileRename,
    ProfileDelete,
    PluginRestore,
    PluginDirectory,
    #[cfg(windows)]
    Keyboard,
    #[cfg(windows)]
    Mouse,
    #[cfg(windows)]
    Device,
}

#[derive(Debug)]
struct CleanupError {
    context: Cleanup,
    operation: std::io::Error,
    cleanup: std::io::Error,
}

impl std::error::Error for CleanupError {}

/// 只有操作与清理均失败时才合并，单独的错误保留原始类型。
fn with_cleanup<T>(
    operation: std::io::Result<T>,
    cleanup: std::io::Result<()>,
    context: Cleanup,
) -> std::io::Result<T> {
    match (operation, cleanup) {
        (Err(operation), Err(cleanup)) => Err(std::io::Error::other(CleanupError {
            context,
            operation,
            cleanup,
        })),
        (operation, cleanup) => cleanup.and(operation),
    }
}

/// 限时重试：至少尝试一次，未成功则按间隔睡眠，到期返回最后一次尝试结果。
pub(crate) fn retry<T, E>(
    timeout: std::time::Duration,
    interval: std::time::Duration,
    mut attempt: impl FnMut() -> Result<T, E>,
) -> Result<T, E> {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        let result = attempt();
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        if result.is_ok() || remaining.is_zero() {
            return result;
        }
        std::thread::sleep(remaining.min(interval));
    }
}

/// 无限重试：失败时上报并等待固定间隔直到成功，供退出路径上必须完成的清理复用。
#[cfg(windows)]
pub(crate) fn retry_forever<E>(
    interval: std::time::Duration,
    mut attempt: impl FnMut() -> Result<(), E>,
    mut report: impl FnMut(&E),
) {
    while let Err(error) = attempt() {
        report(&error);
        std::thread::sleep(interval);
    }
}
