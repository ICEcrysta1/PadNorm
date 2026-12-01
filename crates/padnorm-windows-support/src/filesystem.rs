//! Windows 主机文件系统的路径和文件属性。

use std::borrow::Cow;
use std::fs::Metadata;
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::Path;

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

/// LuaJIT 的文件接口使用进程 UTF-8 代码页，插件路径沿用正斜杠格式。
pub fn lua_path_bytes(path: &Path) -> io::Result<Cow<'_, [u8]>> {
    let path = path.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    Ok(Cow::Owned(path.replace('\\', "/").into_bytes()))
}

#[cfg(any(test, feature = "test-support"))]
#[path = "../tests/src/filesystem_test.rs"]
pub mod test_support;
