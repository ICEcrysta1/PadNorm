//! 构建资源和插件共用的目录内路径检查。

use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;

#[derive(Debug)]
pub(crate) enum PathError {
    Relative(PathBuf),
    Parent(PathBuf),
    Outside(PathBuf),
    Link(PathBuf),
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

/// 统一检查相对路径。在线声明尚未落盘时只检查写法，本地操作还检查实际目录。
pub(crate) fn checked_target(root: Option<&Path>, relative: &Path) -> io::Result<PathBuf> {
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

    // 检查根目录的上级，避免从已被替换为联接的目录之下开始检查。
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
    reason = "这里把普通符号链接检查和 Windows 重解析点检查合并为统一路径规则"
)]
pub(crate) fn reject_link(metadata: &fs::Metadata, path: &Path) -> io::Result<()> {
    let linked = metadata.file_type().is_symlink();
    #[cfg(windows)]
    let linked = {
        use std::os::windows::fs::MetadataExt;
        // 目录联接是重解析点，不能只检查普通符号链接。
        linked || metadata.file_attributes() & 0x400 != 0
    };
    if linked {
        return Err(PathError::Link(path.to_owned()).into());
    }
    Ok(())
}
