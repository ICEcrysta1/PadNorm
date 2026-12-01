//! Windows 主机文件系统的路径和文件属性。

use std::borrow::Cow;
use std::io;
use std::path::Path;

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
