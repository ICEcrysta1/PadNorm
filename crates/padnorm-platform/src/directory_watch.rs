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

impl AsMut<Backend> for ChangeWatch {
    fn as_mut(&mut self) -> &mut Backend {
        &mut self.0
    }
}

impl DirectoryNotifications for ChangeWatch {
    fn open(directory: &Path) -> io::Result<Self> {
        Backend::new(directory).map(Self)
    }

    fn arm(&mut self) -> bool {
        self.0.arm()
    }

    fn wait_any(watches: &mut [&mut Self], timeout: Duration) -> io::Result<Option<usize>> {
        Backend::wait_any(watches, timeout)
    }

    fn cancel(&mut self) {
        self.0.cancel();
    }
}
