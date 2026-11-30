//! 应用、设备、映射与统一设置。

mod i18n;

#[cfg(padnorm_desktop)]
#[path = "ui/assets/mod.rs"]
mod assets;

pub mod app;
mod files;
pub mod mapping;
pub mod messages;
mod paths;
pub mod plugins;
pub mod settings;
mod wait;

#[cfg(padnorm_desktop)]
mod ui;

#[derive(Debug)]
enum Cleanup {
    FileWrite,
    ProfileRename,
    ProfileDelete,
    PluginRestore,
    PluginDirectory,
    #[cfg(padnorm_desktop)]
    Keyboard,
    #[cfg(padnorm_desktop)]
    Mouse,
    #[cfg(padnorm_desktop)]
    Device,
}

#[derive(Debug)]
struct CleanupError {
    context: Cleanup,
    operation: std::io::Error,
    cleanup: std::io::Error,
}

impl std::error::Error for CleanupError {}

impl CleanupError {
    fn after_failure(
        operation: std::io::Error,
        cleanup: std::io::Result<()>,
        context: Cleanup,
    ) -> std::io::Error {
        match cleanup {
            Ok(()) => operation,
            Err(cleanup) => std::io::Error::other(Self {
                context,
                operation,
                cleanup,
            }),
        }
    }
}

/// 只有操作与清理均失败时才合并，单独的错误保留原始类型。
fn with_cleanup<T>(
    operation: std::io::Result<T>,
    cleanup: std::io::Result<()>,
    context: Cleanup,
) -> std::io::Result<T> {
    match operation {
        Err(operation) => Err(CleanupError::after_failure(operation, cleanup, context)),
        Ok(value) => cleanup.map(|()| value),
    }
}
