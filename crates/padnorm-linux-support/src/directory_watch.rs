//! Linux 配置目录及其映射子目录的变更通知。

use std::ffi::CString;
use std::io;
use std::os::fd::AsFd;
use std::os::fd::AsRawFd;
use std::os::fd::FromRawFd;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use crate::wait::readable;
use crate::wait::wait_any_readable;

pub struct ChangeWatch {
    directory: PathBuf,
    pending: Option<OwnedFd>,
}

impl ChangeWatch {
    pub fn new(directory: &Path) -> io::Result<Self> {
        Ok(Self {
            directory: directory.to_owned(),
            pending: Some(watch_tree(directory)?),
        })
    }

    pub fn arm(&mut self) -> bool {
        if self.pending.is_none() {
            self.pending = watch_tree(&self.directory).ok();
        }
        self.pending.is_some()
    }

    pub fn wait_any(
        watches: &mut [impl AsMut<Self>],
        timeout: Duration,
    ) -> io::Result<Option<usize>> {
        let mut descriptors = Vec::with_capacity(watches.len());
        for watch in watches.iter_mut() {
            let fd = watch
                .as_mut()
                .pending
                .as_ref()
                .ok_or(io::ErrorKind::InvalidInput)?;
            descriptors.push(readable(fd.as_fd()));
        }
        let ready = wait_any_readable(&mut descriptors, timeout)?;
        if let Some(index) = ready {
            // 调用方将在重读配置前重新监听，届时会纳入新建或移入的子目录。
            watches[index].as_mut().cancel();
        }
        Ok(ready)
    }

    pub fn cancel(&mut self) {
        self.pending = None;
    }
}

fn watch_tree(directory: &Path) -> io::Result<OwnedFd> {
    let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    let mut directories = vec![directory.to_owned()];
    while let Some(directory) = directories.pop() {
        let path = CString::new(directory.as_os_str().as_bytes())?;
        let mask = libc::IN_ATTRIB
            | libc::IN_CLOSE_WRITE
            | libc::IN_CREATE
            | libc::IN_DELETE
            | libc::IN_DELETE_SELF
            | libc::IN_MOVE_SELF
            | libc::IN_MOVED_FROM
            | libc::IN_MOVED_TO
            | libc::IN_ONLYDIR
            | libc::IN_DONT_FOLLOW;
        if unsafe { libc::inotify_add_watch(fd.as_raw_fd(), path.as_ptr(), mask) } < 0 {
            return Err(io::Error::last_os_error());
        }
        for entry in std::fs::read_dir(directory)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                directories.push(entry.path());
            }
        }
    }
    Ok(fd)
}
