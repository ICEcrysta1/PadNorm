//! Windows 主机文件系统的路径和文件属性。

use std::fs::Metadata;
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use std::path::PathBuf;

use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

#[expect(
    clippy::disallowed_methods,
    reason = "路径检查同时拒绝符号链接和目录联接"
)]
pub fn is_link(metadata: &Metadata) -> bool {
    metadata.file_type().is_symlink()
        || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

pub fn case_insensitive() -> bool {
    true
}

pub fn relative_resource(path: &Path) -> io::Result<PathBuf> {
    let path = path
        .to_str()
        .ok_or_else(|| io::Error::other("运行资源路径必须是 UTF-8"))?;
    Ok(PathBuf::from(path.replace('\\', "/")))
}

pub fn file_stamp(metadata: &Metadata) -> Option<(u64, u64, u64)> {
    Some((
        metadata.len(),
        metadata.last_write_time(),
        metadata.creation_time(),
    ))
}

#[cfg(any(test, feature = "test-support"))]
#[path = "../tests/src/filesystem_test.rs"]
pub mod test_support;
