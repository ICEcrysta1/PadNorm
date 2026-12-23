//! Windows 主机文件系统的路径和文件属性。

use std::borrow::Cow;
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;
use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
use windows_sys::Win32::Storage::FileSystem::FILE_ID_INFO;
use windows_sys::Win32::Storage::FileSystem::FileIdInfo;
use windows_sys::Win32::Storage::FileSystem::GetFileInformationByHandleEx;

pub fn case_insensitive() -> bool {
    true
}

pub fn directory_id(path: &Path) -> io::Result<(u64, u128)> {
    let directory = std::fs::File::options()
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let mut info = FILE_ID_INFO::default();
    let ok = unsafe {
        GetFileInformationByHandleEx(
            directory.as_raw_handle(),
            FileIdInfo,
            std::ptr::from_mut(&mut info).cast(),
            size_of::<FILE_ID_INFO>() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((
        info.VolumeSerialNumber,
        u128::from_le_bytes(info.FileId.Identifier),
    ))
}

/// LuaJIT 的文件接口使用进程 UTF-8 代码页，插件路径沿用正斜杠格式。
pub fn lua_path_bytes(path: &Path) -> io::Result<Cow<'_, [u8]>> {
    let path = path.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    Ok(Cow::Owned(path.replace('\\', "/").into_bytes()))
}

#[cfg(any(test, feature = "test-support"))]
#[path = "../tests/src/filesystem_test.rs"]
pub mod test_support;
