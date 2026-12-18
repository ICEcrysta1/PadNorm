//! 将核心错误保留为可在显示出口翻译的消息。

use std::io;
use std::path::Path;

use fs_kit::FileError;
use fs_kit::PathError;
use padnorm_message::Text;
use padnorm_message::ToText;
use padnorm_message::message;

/// 附上业务路径，把底层错误保留给调用方排查。
pub fn error_at(path: &Path, error: io::Error) -> io::Error {
    let detail = to_text(&error);
    io::Error::new(
        error.kind(),
        message::message_context(path, &detail).with_source(error),
    )
}

pub fn to_text(error: &io::Error) -> Text {
    let Some(inner) = error.get_ref() else {
        return Text::from_io(error);
    };
    if let Some(error) = inner.downcast_ref::<PathError>() {
        return path_error(error);
    }
    if let Some(error) = inner.downcast_ref::<FileError>() {
        return file_error(error);
    }
    if let Some(error) = inner.downcast_ref::<crate::CleanupError>() {
        return error.to_text();
    }
    if let Some(error) = inner.downcast_ref::<crate::mapping::ValidationError>() {
        return error.to_text();
    }
    #[cfg(padnorm_desktop)]
    {
        if let Some(error) = inner.downcast_ref::<crate::mapping::gamepad::DeviceError>() {
            return error.to_text();
        }
        if let Some(error) = inner.downcast_ref::<crate::mapping::gamepad::device::IsolationError>()
        {
            return error.to_text();
        }
        #[cfg(padnorm_uinput)]
        if let Some(error) = inner.downcast_ref::<crate::mapping::injection::OutputError>() {
            return error.to_text();
        }
    }
    if let Some(error) = inner.downcast_ref::<io::Error>() {
        return to_text(error);
    }
    Text::from_io(error)
}

fn path_error(error: &PathError) -> Text {
    match error {
        PathError::Relative(path) => message::err_path_relative(&path.display()),
        PathError::Parent(path) => message::err_path_parent(&path.display()),
        PathError::Outside(path) => message::err_path_outside(&path.display()),
        PathError::Link(path) => message::err_path_link(&path.display()),
    }
}

fn file_error(error: &FileError) -> Text {
    match error {
        FileError::Read { path, source } => message::message_context(path, &to_text(source)),
        FileError::MissingFilename => message::err_settings_missing_filename(),
        FileError::Changed => message::err_settings_external_change(),
        FileError::Cleanup { operation, cleanup } => message::err_cleanup(
            &to_text(operation),
            &message::err_cleanup_write(),
            &to_text(cleanup),
        ),
        FileError::DirectoryRollback {
            operation,
            rollback,
        } => message::err_cleanup(
            &to_text(operation),
            &message::err_plugin_restore(),
            &to_text(rollback),
        ),
    }
}

#[cfg(test)]
#[path = "../../tests/src/integrations/errors_test.rs"]
mod tests;
