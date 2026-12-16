//! Linux 本机 USB/IP 挂接所需的运行条件。

use std::env;
use std::fs::OpenOptions;
use std::io;
use std::os::unix::fs::PermissionsExt;

use padnorm_gamepad::models::OutputKind;

pub fn attach<T>(_: OutputKind, open: impl FnOnce() -> io::Result<(T, u16, u32)>) -> io::Result<T> {
    prepare()?;
    open().map(|(endpoint, _, _)| endpoint)
}

/// VIIPER 通过系统 usbip 客户端挂接设备，提前报告缺失的系统组件或权限。
#[expect(
    clippy::disallowed_methods,
    reason = "检查内核 USB/IP 挂接入口的写权限"
)]
pub(crate) fn prepare() -> io::Result<()> {
    let usbip = env::var_os("PATH").as_deref().is_some_and(|path| {
        env::split_paths(path).any(|directory| {
            directory.join("usbip").metadata().is_ok_and(|metadata| {
                metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
            })
        })
    });
    if !usbip {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "未找到本机 USB/IP 客户端命令 usbip",
        ));
    }

    OpenOptions::new()
        .write(true)
        .open("/sys/devices/platform/vhci_hcd.0/attach")
        .map(drop)
        .map_err(|error| {
            io::Error::new(error.kind(), format!("无法使用 vhci_hcd 挂接设备：{error}"))
        })
}

pub fn cancel_reconnect(_: u16, _: u32) -> io::Result<()> {
    // Linux 的单次挂接由内核持有连接，VIIPER 关闭服务后会自动移除设备。
    Ok(())
}
