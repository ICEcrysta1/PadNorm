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

#[test]
fn file_stamp_matches_native_cache_metadata_order() {
    use std::os::windows::fs::MetadataExt;

    let metadata = fs::metadata(std::env::current_exe().unwrap()).unwrap();
    assert_eq!(
        super::file_stamp(&metadata),
        Some((
            metadata.len(),
            metadata.last_write_time(),
            metadata.creation_time()
        ))
    );
}

#[test]
fn runtime_path_script_rejects_linked_descendants() {
    let root = std::env::temp_dir().join(format!("padnorm-path-rules-{}", std::process::id()));
    let output = root.join("output");
    let outside = root.join("outside");
    let linked = output.join("linked");
    fs::create_dir_all(&output).unwrap();
    fs::create_dir(&outside).unwrap();
    create_directory_link(&outside, &linked).unwrap();

    let status = Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command"])
        .arg(concat!(
            "$ErrorActionPreference = 'Stop'; . $env:PADNORM_TEST_PATH_RULES; ",
            "Assert-RuntimePath $env:PADNORM_TEST_PATH_MISSING; ",
            "try { Assert-RuntimePath $env:PADNORM_TEST_PATH_OUTPUT -Tree } ",
            "catch { if ($_.Exception.Message.Contains($env:PADNORM_TEST_PATH_LINK)) { exit 0 }; throw }; ",
            "exit 1"
        ))
        .env(
            "PADNORM_TEST_PATH_RULES",
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/runtime_paths.ps1"),
        )
        .env("PADNORM_TEST_PATH_MISSING", output.join("missing/file.dll"))
        .env("PADNORM_TEST_PATH_OUTPUT", &output)
        .env("PADNORM_TEST_PATH_LINK", &linked)
        .output()
        .unwrap();
    remove_directory_link(&linked).unwrap();
    assert!(
        root.canonicalize()
            .unwrap()
            .starts_with(std::env::temp_dir().canonicalize().unwrap())
    );
    fs::remove_dir_all(root).unwrap();
    assert!(status.status.success(), "{status:?}");
}
