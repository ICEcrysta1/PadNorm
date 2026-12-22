//! 可中断的设备轮询与原生文件描述符等待。

use std::io;
use std::mem::size_of_val;
use std::os::fd::AsFd;
use std::os::fd::AsRawFd;
use std::os::fd::BorrowedFd;
use std::os::fd::FromRawFd;
use std::os::fd::OwnedFd;
use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

#[derive(Clone)]
pub struct Wake(Arc<OwnedFd>);

impl Wake {
    pub fn new() -> io::Result<Self> {
        let fd = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(Arc::new(unsafe { OwnedFd::from_raw_fd(fd) })))
    }

    pub fn signal(&self) {
        let value = 1u64;
        while unsafe {
            libc::write(
                self.0.as_raw_fd(),
                (&raw const value).cast(),
                size_of_val(&value),
            )
        } < 0
            && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted
        {}
    }

    pub fn clear(&self) {
        // 普通 eventfd 的一次读取会清除当前累计的全部唤醒。
        let mut value = 0u64;
        while unsafe {
            libc::read(
                self.0.as_raw_fd(),
                (&raw mut value).cast(),
                size_of_val(&value),
            )
        } < 0
            && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted
        {}
    }

    pub fn wait(&self, timeout: Duration) {
        let _ = wait_readable(self.0.as_fd(), timeout);
    }
}

pub struct PollTimer(Duration);

impl PollTimer {
    pub fn new(interval: Duration) -> Self {
        Self(interval)
    }

    pub fn wait(&self, wake: &Wake, timeout: Duration) {
        wake.wait(self.0.min(timeout));
    }
}

pub(crate) fn wait_readable(fd: BorrowedFd<'_>, timeout: Duration) -> io::Result<bool> {
    Ok(wait_any_readable(&mut [readable(fd)], timeout)?.is_some())
}

pub(crate) fn readable(fd: BorrowedFd<'_>) -> libc::pollfd {
    libc::pollfd {
        fd: fd.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    }
}

pub(crate) fn wait_any_readable(
    descriptors: &mut [libc::pollfd],
    timeout: Duration,
) -> io::Result<Option<usize>> {
    if descriptors.is_empty() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let started = Instant::now();
    loop {
        let remaining = timeout.saturating_sub(started.elapsed());
        let duration = libc::timespec {
            tv_sec: libc::time_t::try_from(remaining.as_secs()).unwrap_or(libc::time_t::MAX),
            tv_nsec: remaining.subsec_nanos().into(),
        };
        match unsafe {
            libc::ppoll(
                descriptors.as_mut_ptr(),
                descriptors.len() as libc::nfds_t,
                &duration,
                std::ptr::null(),
            )
        } {
            0 => return Ok(None),
            n if n > 0 => {
                return descriptors
                    .iter()
                    .position(|fd| fd.revents & (libc::POLLIN | libc::POLLHUP) != 0)
                    .map(Some)
                    .ok_or_else(|| io::Error::other("文件描述符无法继续等待"));
            }
            _ => {
                let error = io::Error::last_os_error();
                if error.kind() != io::ErrorKind::Interrupted {
                    return Err(error);
                }
            }
        }
    }
}
