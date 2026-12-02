//! 应用生命周期、设备、映射与统一显示出口。

#[cfg(padnorm_desktop)]
#[path = "ui/assets/mod.rs"]
mod assets;

#[cfg(padnorm_desktop)]
pub mod app;
mod files;
pub mod integrations;
pub mod mapping;
pub mod plugins;
pub mod settings;

#[cfg(padnorm_desktop)]
pub mod ui;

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

impl std::fmt::Display for CleanupError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use padnorm_message::ToText;

        self.to_text().fmt(formatter)
    }
}

impl padnorm_message::ToText for CleanupError {
    fn to_text(&self) -> padnorm_message::Text {
        use padnorm_message::message;

        let error = integrations::errors::to_text(&self.operation);
        let rollback = integrations::errors::to_text(&self.cleanup);
        let context = match self.context {
            Cleanup::FileWrite => message::err_cleanup_write(),
            Cleanup::ProfileRename => {
                return message::err_mapping_rename_rollback(&error, &rollback);
            }
            Cleanup::ProfileDelete => {
                return message::err_mapping_delete_rollback(&error, &rollback);
            }
            Cleanup::PluginRestore => message::err_plugin_restore(),
            Cleanup::PluginDirectory => message::err_plugin_cleanup_directory(),
            #[cfg(padnorm_desktop)]
            Cleanup::Keyboard => message::err_device_release_keyboard(),
            #[cfg(padnorm_desktop)]
            Cleanup::Mouse => message::err_device_release_mouse(),
            #[cfg(padnorm_desktop)]
            Cleanup::Device => message::err_device_restore(),
        };
        message::err_cleanup(&error, &context, &rollback)
    }
}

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
