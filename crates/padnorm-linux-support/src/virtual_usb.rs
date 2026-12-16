//! 由已授权的子进程挂接本次发布的本机 USB/IP 端点。

use std::io;

use crate::hiding::Authorization;

pub(crate) fn attach<T>(
    task: &mut Authorization,
    open: impl FnOnce(bool) -> io::Result<(T, u16, u32)>,
) -> io::Result<T> {
    let (output, port, bus) = open(false)?;
    task.attach(port, bus)?;
    Ok(output)
}

pub fn cancel_reconnect(_: u16, _: u32) -> io::Result<()> {
    // Linux 的单次挂接由内核持有连接，VIIPER 关闭服务后会自动移除设备。
    Ok(())
}
