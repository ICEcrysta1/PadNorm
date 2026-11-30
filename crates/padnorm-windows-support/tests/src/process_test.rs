//! 插件进程测试用的系统退出观察。

use std::io;
use std::os::windows::io::AsRawHandle;
use std::os::windows::io::FromRawHandle;
use std::os::windows::io::OwnedHandle;
use std::time::Duration;

use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
use windows_sys::Win32::Foundation::WAIT_TIMEOUT;
use windows_sys::Win32::System::Threading::OpenProcess;
use windows_sys::Win32::System::Threading::PROCESS_SYNCHRONIZE;
use windows_sys::Win32::System::Threading::WaitForSingleObject;

/// 持有被观察进程的身份，便于独立核对工作进程是否由宿主回收。
pub struct ProcessExit(OwnedHandle);

impl ProcessExit {
    pub fn observe(pid: u32) -> io::Result<Self> {
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(unsafe { OwnedHandle::from_raw_handle(handle) }))
    }

    /// 等待进程退出，超时返回 false。
    pub fn wait(&self, timeout: Duration) -> io::Result<bool> {
        let timeout = crate::wait::wait_millis(timeout);
        match unsafe { WaitForSingleObject(self.0.as_raw_handle(), timeout) } {
            WAIT_OBJECT_0 => Ok(true),
            WAIT_TIMEOUT => Ok(false),
            _ => Err(io::Error::last_os_error()),
        }
    }
}
