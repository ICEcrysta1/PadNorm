//! 可移植相对路径与目录边界检查。

use std::fmt;
use std::fs;
use std::io;
#[cfg(windows)]
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use std::path::PathBuf;

#[derive(Debug)]
pub enum PathError {
    Relative(PathBuf),
    Parent(PathBuf),
    Outside(PathBuf),
    Link(PathBuf),
}

impl fmt::Display for PathError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Relative(path) => write!(formatter, "无效的相对路径 {}", path.display()),
            Self::Parent(path) => write!(formatter, "路径中的父项必须是目录 {}", path.display()),
            Self::Outside(path) => write!(formatter, "路径越出所属目录 {}", path.display()),
            Self::Link(path) => write!(formatter, "路径包含链接或重解析点 {}", path.display()),
        }
    }
}

impl std::error::Error for PathError {}

impl From<PathError> for io::Error {
    fn from(error: PathError) -> Self {
        let kind = match error {
            PathError::Parent(_) => io::ErrorKind::NotADirectory,
            _ => io::ErrorKind::InvalidData,
        };
        Self::new(kind, error)
    }
}

/// 校验以 `/` 分隔的相对路径。指定根目录时，逐段检查已存在的目录和文件。
pub fn checked_target(root: Option<&Path>, relative: &Path) -> io::Result<PathBuf> {
    if relative
        .as_os_str()
        .as_encoded_bytes()
        .split(|&byte| byte == b'/')
        .any(|part| {
            part.is_empty()
                || part.ends_with(b".")
                || part.ends_with(b" ")
                || part.iter().any(|byte| matches!(byte, b'\\' | b':' | 0))
        })
    {
        return Err(PathError::Relative(relative.to_owned()).into());
    }
    let Some(root) = root else {
        return Ok(relative.to_owned());
    };

    // 先检查根目录的上级，避免从链接指向的目录之下开始检查。
    let absolute = std::path::absolute(root)?;
    let directories: Vec<_> = absolute.ancestors().collect();
    for directory in directories.into_iter().rev() {
        match fs::symlink_metadata(directory) {
            Ok(metadata) => {
                reject_link(&metadata, directory)?;
                if !metadata.is_dir() {
                    return Err(PathError::Parent(directory.to_owned()).into());
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(root.join(relative)),
            Err(error) => return Err(error),
        }
    }
    let base = absolute.canonicalize()?;
    let mut target = absolute;
    let mut parts = relative.components().peekable();
    while let Some(part) = parts.next() {
        target.push(part);
        let metadata = match fs::symlink_metadata(&target) {
            Ok(metadata) => metadata,
            // 后续路径可由调用方创建，已存在的父目录均已检查。
            Err(error) if error.kind() == io::ErrorKind::NotFound => break,
            Err(error) => return Err(error),
        };
        reject_link(&metadata, &target)?;
        if !target.canonicalize()?.starts_with(&base) {
            return Err(PathError::Outside(target).into());
        }
        if parts.peek().is_some() && !metadata.is_dir() {
            return Err(PathError::Parent(target).into());
        }
    }
    Ok(root.join(relative))
}

#[expect(
    clippy::disallowed_methods,
    reason = "文件路径校验统一拒绝链接及重解析点"
)]
fn reject_link(metadata: &fs::Metadata, path: &Path) -> io::Result<()> {
    let link = metadata.file_type().is_symlink();
    #[cfg(windows)]
    let link = {
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        link || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    };
    if link {
        return Err(PathError::Link(path.to_owned()).into());
    }
    Ok(())
}
