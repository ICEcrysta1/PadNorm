//! 应用、设备、映射与统一设置。

#[macro_use]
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
