//! 插件进程测试用的 Linux 退出观察。

use std::io;
use std::os::fd::AsFd;
use std::os::fd::OwnedFd;
use std::time::Duration;

pub struct ProcessExit(OwnedFd);

impl ProcessExit {
    pub fn observe(pid: u32) -> io::Result<Self> {
        super::pidfd(pid).map(Self)
    }

    pub fn wait(&self, timeout: Duration) -> io::Result<bool> {
        crate::wait::wait_readable(self.0.as_fd(), timeout)
    }
}
