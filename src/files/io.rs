//! 通用文件操作的应用入口与结构化错误。

use std::io;
use std::path::Path;
use std::path::PathBuf;

use ::files::FileError;
use ::files::PathError;
pub(crate) use ::files::WriteMode;
use padnorm_message::message;

pub(crate) fn checked_target(root: Option<&Path>, relative: &Path) -> io::Result<PathBuf> {
    ::files::checked_target(root, relative).map_err(|error| {
        let kind = error.kind();
        match error.downcast::<PathError>() {
            Ok(error) => {
                let detail = match &error {
                    PathError::Relative(path) => message::err_path_relative(&path.display()),
                    PathError::Parent(path) => message::err_path_parent(&path.display()),
                    PathError::Outside(path) => message::err_path_outside(&path.display()),
                    PathError::Link(path) => message::err_path_link(&path.display()),
                };
                io::Error::new(kind, detail.with_source(error))
            }
            Err(error) => error,
        }
    })
}

pub(crate) fn error_at(path: &Path, error: io::Error) -> io::Error {
    let detail = crate::integrations::errors::to_text(&error);
    io::Error::new(
        error.kind(),
        message::message_context(&path.display(), &detail).with_source(error),
    )
}

pub(crate) fn read_bytes(path: &Path) -> io::Result<Vec<u8>> {
    ::files::read_bytes(path).map_err(file_error)
}

pub(crate) fn read_text(path: &Path) -> io::Result<String> {
    ::files::read_text(path).map_err(file_error)
}

pub(crate) fn read_if_present(path: &Path) -> io::Result<Option<String>> {
    ::files::read_if_present(path).map_err(file_error)
}

pub(crate) fn create_if_missing(path: &Path, content: &str) -> io::Result<()> {
    ::files::create_if_missing(path, content).map_err(file_error)
}

pub(crate) fn save_config<T>(
    path: &Path,
    parse: impl FnOnce(Option<&str>) -> io::Result<T>,
    mutate: impl FnOnce(&mut T) -> io::Result<()>,
    validate: impl FnOnce(&mut T) -> io::Result<()>,
    serialize: impl FnOnce(&T) -> io::Result<String>,
) -> io::Result<(T, String)> {
    ::files::save_config(path, parse, mutate, validate, serialize).map_err(file_error)
}

pub(crate) fn repair_file(
    path: &Path,
    original: Option<&str>,
    replacement: &str,
) -> io::Result<String> {
    ::files::repair_file(path, original, replacement).map_err(file_error)
}

pub(crate) fn save_file(path: &Path, content: &str, mode: WriteMode<'_>) -> io::Result<()> {
    ::files::save_file(path, content, mode).map_err(file_error)
}

pub(crate) fn save_stream(path: &Path, source: impl io::Read) -> io::Result<()> {
    ::files::save_stream(path, source).map_err(file_error)
}

fn file_error(error: io::Error) -> io::Error {
    let kind = error.kind();
    match error.downcast::<FileError>() {
        Ok(FileError::Read { path, source }) => error_at(&path, source),
        Ok(error @ FileError::MissingFilename) => io::Error::new(
            kind,
            message::err_settings_missing_filename().with_source(error),
        ),
        Ok(error @ FileError::Changed) => io::Error::new(
            kind,
            message::err_settings_external_change().with_source(error),
        ),
        Ok(FileError::Cleanup { operation, cleanup }) => crate::CleanupError::after_failure(
            file_error(operation),
            Err(cleanup),
            crate::Cleanup::FileWrite,
        ),
        Err(error) => error,
    }
}
