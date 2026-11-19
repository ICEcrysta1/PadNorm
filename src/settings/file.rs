//! 配置文件的串行写入、排他新建和原文比较。

use std::{fs, io, io::Write, path::Path};

static FILE_WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[derive(Clone, Copy)]
pub(crate) enum WriteMode<'a> {
    CreateNew,
    Overwrite,
    IfUnchanged(&'a str),
}

pub(crate) fn create_if_missing(path: &Path, content: &str) -> io::Result<()> {
    match save_file(path, content, WriteMode::CreateNew) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error),
    }
}

/// 配置文件统一写盘入口；串行完成原文检查和替换，首次创建保留排他语义。
pub(crate) fn save_file(path: &Path, content: &str, mode: WriteMode<'_>) -> io::Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};

    let _write = FILE_WRITE
        .lock()
        .map_err(|error| io::Error::other(error.to_string()))?;
    static NEXT_FILE: AtomicU64 = AtomicU64::new(0);
    let filename = path.file_name().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            i18n!(err_settings_missing_filename),
        )
    })?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let destination = if matches!(mode, WriteMode::CreateNew) {
        path.to_owned()
    } else {
        path.with_file_name(format!(
            ".{}.{}.{}.tmp",
            filename.to_string_lossy(),
            std::process::id(),
            NEXT_FILE.fetch_add(1, Ordering::Relaxed),
        ))
    };
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&destination)?;
    let result = (|| {
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        drop(file);
        if matches!(mode, WriteMode::CreateNew) {
            return Ok(());
        }
        if let WriteMode::IfUnchanged(expected) = mode
            && fs::read_to_string(path)? != expected
        {
            return Err(io::Error::other(i18n!(err_settings_external_change)));
        }
        fs::rename(&destination, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&destination);
    }
    result
}

#[cfg(test)]
#[path = "../../tests/src/settings/file_test.rs"]
mod tests;
