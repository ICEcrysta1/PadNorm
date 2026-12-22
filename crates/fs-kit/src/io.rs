//! 读取文件、条件写入及失败清理。

use std::fmt;
use std::fs;
use std::hash::DefaultHasher;
use std::hash::Hasher;
use std::io;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

use super::checked_target;

static FILE_WRITE: Mutex<()> = Mutex::new(());
static NEXT_FILE: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
pub enum FileError {
    Read {
        path: PathBuf,
        source: io::Error,
    },
    MissingFilename,
    Changed,
    Cleanup {
        operation: io::Error,
        cleanup: io::Error,
    },
    /// 目录替换失败，且无法确认原目录已恢复。
    DirectoryRollback {
        operation: io::Error,
        rollback: io::Error,
    },
}

impl fmt::Display for FileError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read { path, source } => {
                write!(formatter, "读取 {} 失败（{source}）", path.display())
            }
            Self::MissingFilename => formatter.write_str("路径缺少文件名"),
            Self::Changed => formatter.write_str("文件内容已被修改"),
            Self::Cleanup { operation, cleanup } => {
                write!(formatter, "{operation}，清理未完成的写入失败（{cleanup}）")
            }
            Self::DirectoryRollback {
                operation,
                rollback,
            } => {
                write!(formatter, "{operation}，回滚目录替换失败（{rollback}）")
            }
        }
    }
}

impl std::error::Error for FileError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read { source, .. }
            | Self::Cleanup {
                operation: source, ..
            }
            | Self::DirectoryRollback {
                operation: source, ..
            } => Some(source),
            Self::MissingFilename | Self::Changed => None,
        }
    }
}

impl From<FileError> for io::Error {
    fn from(error: FileError) -> Self {
        let kind = match &error {
            FileError::Read { source, .. } => source.kind(),
            FileError::MissingFilename => io::ErrorKind::InvalidInput,
            FileError::Changed
            | FileError::Cleanup { .. }
            | FileError::DirectoryRollback { .. } => io::ErrorKind::Other,
        };
        Self::new(kind, error)
    }
}

#[derive(Clone, Copy)]
pub enum WriteMode<'a> {
    CreateNew,
    Overwrite,
    IfUnchanged(&'a str),
}

pub(super) fn read_error(path: &Path, source: io::Error) -> io::Error {
    FileError::Read {
        path: path.to_owned(),
        source,
    }
    .into()
}

/// 读取文件原始字节，失败时附带路径。
pub fn read_bytes(path: &Path) -> io::Result<Vec<u8>> {
    fs::read(path).map_err(|source| read_error(path, source))
}

/// 读取 UTF-8 文本，失败时附带路径。
#[allow(clippy::disallowed_methods, reason = "统一读取 UTF-8 文本并保留路径")]
pub fn read_text(path: &Path) -> io::Result<String> {
    fs::read_to_string(path).map_err(|source| read_error(path, source))
}

pub fn read_if_present(path: &Path) -> io::Result<Option<String>> {
    match read_text(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// 文件缺失时尝试排他创建，然后读取实际文件，包括由同时创建的调用方写入的内容。
pub fn read_or_create_text(
    path: &Path,
    default: impl FnOnce() -> io::Result<String>,
) -> io::Result<String> {
    if let Some(text) = read_if_present(path)? {
        return Ok(text);
    }
    match save_file(path, &default()?, WriteMode::CreateNew) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    read_text(path)
}

/// prepare 返回修改后的配置及是否修复了原文，校验和序列化通过后再条件写回。
pub fn save_config<T>(
    path: &Path,
    prepare: impl FnOnce(Option<&str>) -> io::Result<(T, bool)>,
    validate: impl FnOnce(&mut T) -> io::Result<()>,
    serialize: impl FnOnce(&T) -> io::Result<String>,
) -> io::Result<(T, String)> {
    let text = read_if_present(path)?;
    let (mut value, repaired) = prepare(text.as_deref())?;
    validate(&mut value)?;
    let content = serialize(&value)?;
    save_config_text(path, text.as_deref(), &content, repaired)?;
    Ok((value, content))
}

/// 写入调用方生成的修复内容，若原文已被改动，则返回实际读到的新内容。
pub fn repair_file(path: &Path, original: Option<&str>, replacement: &str) -> io::Result<String> {
    if let Err(error) = save_config_text(path, original, replacement, true) {
        return match read_text(path) {
            Ok(current) if original != Some(current.as_str()) => Ok(current),
            _ => Err(error),
        };
    }
    Ok(replacement.to_owned())
}

fn save_config_text(
    path: &Path,
    original: Option<&str>,
    content: &str,
    repaired: bool,
) -> io::Result<()> {
    let Some(original) = original else {
        return save_file(path, content, WriteMode::CreateNew);
    };
    if repaired && original != content {
        if read_text(path)? != original {
            return Err(FileError::Changed.into());
        }
        let mut hash = DefaultHasher::new();
        hash.write(original.as_bytes());
        let backup = path.with_added_extension(format!("{:016x}.bac", hash.finish()));
        // 排他创建防止覆盖历史备份。同名时只有原文完全一致才可复用。
        match save_file(&backup, original, WriteMode::CreateNew) {
            Ok(()) => {}
            Err(error)
                if error.kind() == io::ErrorKind::AlreadyExists
                    && fs::symlink_metadata(&backup)?.is_file()
                    && read_bytes(&backup)? == original.as_bytes() => {}
            Err(error) => return Err(error),
        }
    }
    save_file(path, content, WriteMode::IfUnchanged(original))
}

/// 文本写入在同进程内串行执行，条件替换和排他新建共用写入流程。
pub fn save_file(path: &Path, content: &str, mode: WriteMode<'_>) -> io::Result<()> {
    let _write = FILE_WRITE
        .lock()
        .map_err(|error| io::Error::other(error.to_string()))?;
    write_file(path, mode, |file| file.write_all(content.as_bytes()))
}

/// 将流写入同目录临时文件，完成后替换目标。
pub fn save_stream(path: &Path, mut source: impl io::Read) -> io::Result<()> {
    write_file(path, WriteMode::Overwrite, |file| {
        io::copy(&mut source, file).map(|_| ())
    })
}

/// 校验目标路径，只在内容变化时复制文件，沿用源文件权限。
pub fn copy_if_changed(source: &Path, root: &Path, relative: &Path) -> io::Result<()> {
    let destination = checked_target(Some(root), relative)?;
    let content = read_bytes(source)?;
    match fs::read(&destination) {
        Ok(previous) if content == previous => return Ok(()),
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(source, destination).map(|_| ())
}

#[allow(
    clippy::disallowed_methods,
    reason = "统一执行排他创建、同步与失败清理"
)]
fn write_file(
    path: &Path,
    mode: WriteMode<'_>,
    write: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> io::Result<()> {
    let filename = path.file_name().ok_or(FileError::MissingFilename)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let create_new = matches!(mode, WriteMode::CreateNew);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    let (destination, mut file) = if create_new {
        (path.to_owned(), options.open(path)?)
    } else {
        loop {
            let name = format!(
                ".files.{}.{}.tmp",
                std::process::id(),
                NEXT_FILE.fetch_add(1, Ordering::Relaxed),
            );
            if filename
                .to_str()
                .is_some_and(|filename| filename.eq_ignore_ascii_case(&name))
            {
                continue;
            }
            let temporary = path.with_file_name(name);
            match options.open(&temporary) {
                Ok(file) => break (temporary, file),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
    };
    let result = (|| {
        write(&mut file)?;
        file.sync_all()?;
        drop(file);
        if create_new {
            return Ok(());
        }
        if let WriteMode::IfUnchanged(expected) = mode
            && read_text(path)? != expected
        {
            return Err(FileError::Changed.into());
        }
        fs::rename(&destination, path)
    })();
    if let Err(operation) = result {
        return match fs::remove_file(&destination) {
            Ok(()) => Err(operation),
            Err(cleanup) => Err(FileError::Cleanup { operation, cleanup }.into()),
        };
    }
    result
}

#[cfg(test)]
#[path = "../tests/src/io_test.rs"]
mod tests;
