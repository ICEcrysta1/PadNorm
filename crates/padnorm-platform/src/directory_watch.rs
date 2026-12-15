//! 为文件监视选择当前平台的目录通知后端。

use std::io;
use std::path::Path;
use std::time::Duration;

use fs_kit::watch::DirectoryNotifications;

#[cfg(padnorm_desktop)]
use crate::backend::directory_watch::ChangeWatch as Backend;
#[cfg(not(padnorm_desktop))]
use crate::portable::directory_watch::ChangeWatch as Backend;

pub struct ChangeWatch(Backend);

impl DirectoryNotifications for ChangeWatch {
    fn open(directory: &Path) -> io::Result<Self> {
        Backend::new(directory).map(Self)
    }

    fn arm(&mut self) -> bool {
        self.0.arm()
    }

    fn wait(&mut self, timeout: Duration) -> io::Result<Option<()>> {
        self.0.wait(timeout)
    }

    fn cancel(&mut self) {
        self.0.cancel();
    }
}
