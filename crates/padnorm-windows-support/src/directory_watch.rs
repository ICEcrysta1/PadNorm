//! Windows 原生目录变更通知。

use std::cell::UnsafeCell;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::os::windows::io::FromRawHandle;
use std::os::windows::io::OwnedHandle;
use std::path::Path;
use std::time::Duration;

use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
use windows_sys::Win32::Foundation::WAIT_TIMEOUT;
use windows_sys::Win32::Storage::FileSystem::CreateFileW;
use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;
use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OVERLAPPED;
use windows_sys::Win32::Storage::FileSystem::FILE_LIST_DIRECTORY;
use windows_sys::Win32::Storage::FileSystem::FILE_NOTIFY_CHANGE_DIR_NAME;
use windows_sys::Win32::Storage::FileSystem::FILE_NOTIFY_CHANGE_FILE_NAME;
use windows_sys::Win32::Storage::FileSystem::FILE_NOTIFY_CHANGE_LAST_WRITE;
use windows_sys::Win32::Storage::FileSystem::FILE_NOTIFY_CHANGE_SIZE;
use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_DELETE;
use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_WRITE;
use windows_sys::Win32::Storage::FileSystem::OPEN_EXISTING;
use windows_sys::Win32::Storage::FileSystem::ReadDirectoryChangesW;
use windows_sys::Win32::System::IO::CancelIoEx;
use windows_sys::Win32::System::IO::GetOverlappedResult;
use windows_sys::Win32::System::IO::OVERLAPPED;
use windows_sys::Win32::System::Threading::CreateEventW;
use windows_sys::Win32::System::Threading::ResetEvent;
use windows_sys::Win32::System::Threading::WaitForSingleObject;

pub struct ChangeWatch {
    directory: OwnedHandle,
    event: OwnedHandle,
    buffer: Vec<u32>,
    // 异步 I/O 完成前，系统持有该地址，即使监视器值被移动也必须有效。
    overlapped: Box<UnsafeCell<OVERLAPPED>>,
    pending: bool,
}

impl ChangeWatch {
    pub fn new(directory: &Path) -> io::Result<Self> {
        let wide: Vec<u16> = directory
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                FILE_LIST_DIRECTORY,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
                std::ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let directory = unsafe { OwnedHandle::from_raw_handle(handle) };
        let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
        if event.is_null() {
            return Err(io::Error::last_os_error());
        }
        let event = unsafe { OwnedHandle::from_raw_handle(event) };
        let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
        overlapped.hEvent = event.as_raw_handle();
        Ok(Self {
            directory,
            event,
            buffer: vec![0; 1024],
            overlapped: Box::new(UnsafeCell::new(overlapped)),
            pending: false,
        })
    }

    /// 武装一次目录变更通知，已有待处理的通知时继续等待该通知。
    pub fn arm(&mut self) -> bool {
        if self.pending {
            return true;
        }
        self.pending = unsafe {
            ResetEvent(self.event.as_raw_handle()) != 0
                && ReadDirectoryChangesW(
                    self.directory.as_raw_handle(),
                    self.buffer.as_mut_ptr().cast(),
                    (self.buffer.len() * std::mem::size_of::<u32>()) as u32,
                    1,
                    FILE_NOTIFY_CHANGE_FILE_NAME
                        | FILE_NOTIFY_CHANGE_DIR_NAME
                        | FILE_NOTIFY_CHANGE_SIZE
                        | FILE_NOTIFY_CHANGE_LAST_WRITE,
                    std::ptr::null_mut(),
                    self.overlapped.get(),
                    None,
                ) != 0
        };
        self.pending
    }

    /// 在给定时长内等待一次通知；缓冲溢出等完成错误也交给调用方重读磁盘。
    pub fn wait(&mut self, timeout: Duration) -> io::Result<Option<()>> {
        // Win32 使用整毫秒，向上取整并保留无限等待的哨兵值。
        let timeout = timeout
            .as_nanos()
            .div_ceil(1_000_000)
            .min(u128::from(u32::MAX - 1)) as u32;
        match unsafe { WaitForSingleObject(self.event.as_raw_handle(), timeout) } {
            WAIT_OBJECT_0 => {
                self.finish();
                Ok(Some(()))
            }
            WAIT_TIMEOUT => Ok(None),
            _ => Err(io::Error::last_os_error()),
        }
    }

    /// 取消并等待内核结束写入，随后可以重新武装或释放内存。
    pub fn cancel(&mut self) {
        if self.pending {
            unsafe { CancelIoEx(self.directory.as_raw_handle(), self.overlapped.get()) };
            self.finish();
        }
    }

    fn finish(&mut self) {
        let mut returned = 0;
        unsafe {
            GetOverlappedResult(
                self.directory.as_raw_handle(),
                self.overlapped.get(),
                &mut returned,
                1,
            );
        }
        self.pending = false;
    }
}

impl Drop for ChangeWatch {
    fn drop(&mut self) {
        self.cancel();
    }
}
