//! 需要原生文件系统行为的测试夹具。

use std::fs;
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::process::Command;

use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

/// 持有返回的句柄时允许其他读取者打开文件，并阻止写入、替换和删除。
pub fn protect_file(path: &Path) -> io::Result<fs::File> {
    fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)
}

/// 创建用于验证路径保护的目录链接。
pub fn create_directory_link(target: &Path, link: &Path) -> io::Result<()> {
    let output = Command::new("cmd.exe")
        .args(["/D", "/C", "mklink", "/J"])
        .arg(std::path::absolute(link)?)
        .arg(std::path::absolute(target)?)
        .output()?;
    if output.status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("{output:?}")))
    }
}

/// 仅移除测试链接。
pub fn remove_directory_link(link: &Path) -> io::Result<()> {
    fs::remove_dir(link)
}
