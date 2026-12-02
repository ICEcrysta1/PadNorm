//! 设备循环使用的 Windows 唤醒事件和高精度等待。

use std::io;
use std::os::windows::io::AsRawHandle;
use std::os::windows::io::FromRawHandle;
use std::os::windows::io::OwnedHandle;
use std::ptr::null;
use std::sync::Arc;
use std::time::Duration;

use windows_sys::Win32::System::Threading::CREATE_WAITABLE_TIMER_HIGH_RESOLUTION;
use windows_sys::Win32::System::Threading::CreateEventW;
use windows_sys::Win32::System::Threading::CreateWaitableTimerExW;
use windows_sys::Win32::System::Threading::ResetEvent;
use windows_sys::Win32::System::Threading::SYNCHRONIZATION_SYNCHRONIZE;
use windows_sys::Win32::System::Threading::SetEvent;
use windows_sys::Win32::System::Threading::SetWaitableTimer;
use windows_sys::Win32::System::Threading::TIMER_MODIFY_STATE;
use windows_sys::Win32::System::Threading::WaitForMultipleObjects;
use windows_sys::Win32::System::Threading::WaitForSingleObject;

#[derive(Clone)]
pub struct Wake(Arc<OwnedHandle>);

impl Wake {
    pub fn new() -> io::Result<Self> {
        let handle = unsafe { CreateEventW(null(), 1, 0, null()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(Arc::new(unsafe {
            OwnedHandle::from_raw_handle(handle)
        })))
    }

    pub fn signal(&self) {
        unsafe { SetEvent(self.0.as_raw_handle()) };
    }

    pub fn clear(&self) {
        unsafe { ResetEvent(self.0.as_raw_handle()) };
    }

    pub fn wait(&self, timeout: Duration) {
        unsafe { WaitForSingleObject(self.0.as_raw_handle(), wait_millis(timeout)) };
    }
}

pub struct PollTimer {
    timer: Option<OwnedHandle>,
    interval: Duration,
    due: i64,
}

impl PollTimer {
    pub fn new(interval: Duration) -> Self {
        let timer = unsafe {
            CreateWaitableTimerExW(
                null(),
                null(),
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_MODIFY_STATE | SYNCHRONIZATION_SYNCHRONIZE,
            )
        };
        Self {
            timer: (!timer.is_null()).then(|| unsafe { OwnedHandle::from_raw_handle(timer) }),
            interval,
            due: -((interval.as_nanos() / 100).clamp(1, i64::MAX as u128) as i64),
        }
    }

    pub fn wait(&self, wake: &Wake, timeout: Duration) {
        if let Some(timer) = &self.timer
            && unsafe { SetWaitableTimer(timer.as_raw_handle(), &self.due, 0, None, null(), 0) }
                != 0
        {
            let handles = [wake.0.as_raw_handle(), timer.as_raw_handle()];
            unsafe {
                WaitForMultipleObjects(
                    handles.len() as u32,
                    handles.as_ptr(),
                    0,
                    wait_millis(timeout),
                );
            }
        } else {
            wake.wait(self.interval);
        }
    }
}

pub(crate) fn wait_millis(timeout: Duration) -> u32 {
    timeout.as_millis().min(u128::from(u32::MAX - 1)) as u32
}
