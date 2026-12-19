//! Linux 桌面文件选择、导出路径确认与系统默认浏览器。

use std::ffi::OsString;
use std::io;
use std::os::unix::ffi::OsStringExt;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;

pub fn open_url(url: &str) -> io::Result<()> {
    let status = Command::new("xdg-open").arg(url).status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(status.to_string()))
    }
}

pub struct Filter<'a> {
    pub label: &'a str,
    pub patterns: &'a [&'a str],
}

pub fn select_file(
    title: &str,
    filter: Filter<'_>,
    suggested: Option<(&str, &str)>,
) -> io::Result<Option<PathBuf>> {
    let mut command = Command::new("zenity");
    command
        .arg("--file-selection")
        .arg(format!("--title={title}"))
        .arg(format!(
            "--file-filter={} | {}",
            filter.label,
            filter.patterns.join(" ")
        ));
    if let Some((name, extension)) = suggested {
        let name = Path::new(name);
        let filename = if name.extension().is_none() {
            name.with_extension(extension)
        } else {
            name.to_owned()
        };
        let mut option = OsString::from("--filename=");
        option.push(filename);
        // GTK 3 需要此选项，GTK 4 的保存对话框会直接处理覆盖确认。
        command.args(["--save", "--confirm-overwrite"]).arg(option);
    }
    let output = command.output().map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            io::Error::new(error.kind(), "缺少桌面文件选择器 zenity")
        } else {
            error
        }
    })?;
    match output.status.code() {
        Some(0) => {
            let mut path = output.stdout;
            if path.last() == Some(&b'\n') {
                path.pop();
            }
            if path.is_empty() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "文件选择器返回了空路径",
                ));
            }
            Ok(Some(PathBuf::from(OsString::from_vec(path))))
        }
        Some(1) => Ok(None),
        _ => Err(io::Error::other(format!(
            "zenity {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim_end()
        ))),
    }
}
