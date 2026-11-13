//! 独占实体 USB HID；输入和控制共享句柄，各自使用独立 OVERLAPPED。

use hidapi::HidApi;
use std::{
    ffi::{CStr, CString},
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::{null, null_mut},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Devices::HumanInterfaceDevice::{HidD_FlushQueue, HidD_SetNumInputBuffers},
    Foundation::{
        ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
        WAIT_TIMEOUT,
    },
    Storage::FileSystem::{CreateFileW, FILE_FLAG_OVERLAPPED, OPEN_EXISTING, ReadFile, WriteFile},
    System::{
        IO::{CancelIoEx, DeviceIoControl, GetOverlappedResult, OVERLAPPED},
        Threading::{CreateEventW, ResetEvent, WaitForMultipleObjects, WaitForSingleObject},
    },
};

use super::InputReport;
use crate::devices::gamepad::DeviceDefinition;

pub(super) struct Physical {
    handle: Arc<OwnedHandle>,
    input_event: OwnedHandle,
    input: Box<PendingInput>,
    pub control: Mutex<PhysicalControl>,
    pub descriptor: Vec<u8>,
    pub instance_id: String,
}

struct PendingInput {
    bytes: [u8; 64],
    overlapped: OVERLAPPED,
    pending: bool,
}

pub(super) struct PhysicalMetadata {
    pub descriptor: Vec<u8>,
    pub instance_id: String,
    path: CString,
}

impl Physical {
    /// 只读取元数据；返回前释放临时共享句柄，隐藏后才能原子取得独占访问。
    pub fn discover(
        model: &'static DeviceDefinition,
        selected_path: Option<&str>,
    ) -> io::Result<PhysicalMetadata> {
        let api = HidApi::new().map_err(io::Error::other)?;
        let paths: Vec<CString> = api
            .device_list()
            .filter(|device| super::matches_hid(model, device))
            .filter(|device| {
                selected_path.is_none_or(|selected| device.path().to_bytes() == selected.as_bytes())
            })
            .map(|d| d.path().to_owned())
            .collect();
        if paths.len() != 1 {
            return Err(io::Error::other(i18n!(
                err_device_usb_count,
                model.name,
                paths.len()
            )));
        }
        let path = &paths[0];
        let reader = api.open_path(path).map_err(io::Error::other)?;
        let mut descriptor = vec![0; 4096];
        let size = reader
            .get_report_descriptor(&mut descriptor)
            .map_err(io::Error::other)?;
        if size == 0 || size == descriptor.len() {
            return Err(io::Error::other(i18n!(err_device_hid_descriptor)));
        }
        descriptor.truncate(size);
        let instance_id = path
            .to_str()
            .map_err(io::Error::other)?
            .strip_prefix(r"\\?\")
            .and_then(|p| p.split("#{").next())
            .ok_or_else(|| io::Error::other(i18n!(err_device_hid_path)))?
            .replace('#', "\\")
            .to_ascii_uppercase();
        Ok(PhysicalMetadata {
            descriptor,
            instance_id,
            path: path.clone(),
        })
    }

    /// 初始化虚拟设备完成后清空输入队列，避免转发初始化期间积压的旧报告。
    pub fn start_input(&mut self) -> io::Result<()> {
        // 承受短暂的线程调度停顿；只扩大缓存容量，不改变设备轮询间隔。
        if !unsafe { HidD_SetNumInputBuffers(self.handle.as_raw_handle(), 512) } {
            return Err(io::Error::other(i18n!(
                err_device_hid_buffer,
                io::Error::last_os_error()
            )));
        }
        if !unsafe { HidD_FlushQueue(self.handle.as_raw_handle()) } {
            return Err(io::Error::other(i18n!(
                err_device_flush_input,
                self.instance_id,
                io::Error::last_os_error()
            )));
        }
        Ok(())
    }

    pub fn read(&mut self) -> io::Result<Option<InputReport>> {
        self.read_with_wake(null_mut())
    }

    pub(super) fn read_with_wake(&mut self, wake: HANDLE) -> io::Result<Option<InputReport>> {
        let input = &mut *self.input;
        let mut size = 0;
        if !input.pending {
            if unsafe { ResetEvent(self.input_event.as_raw_handle()) } == 0 {
                return Err(io::Error::last_os_error());
            }
            input.overlapped = unsafe { std::mem::zeroed() };
            input.overlapped.hEvent = self.input_event.as_raw_handle();
            let result = unsafe {
                ReadFile(
                    self.handle.as_raw_handle(),
                    input.bytes.as_mut_ptr(),
                    64,
                    &mut size,
                    &mut input.overlapped,
                )
            };
            if result == 0 {
                let error = io::Error::last_os_error();
                if error.raw_os_error() != Some(ERROR_IO_PENDING as i32) {
                    return Err(error);
                }
            }
            input.pending = true;
        }
        let handles = [self.input_event.as_raw_handle(), wake];
        let count = if wake.is_null() { 1 } else { 2 };
        let wait = unsafe {
            WaitForMultipleObjects(
                count,
                handles.as_ptr(),
                0,
                if wake.is_null() { 250 } else { 10 },
            )
        };
        if wait == WAIT_TIMEOUT || wait == WAIT_OBJECT_0 + 1 {
            return Ok(None);
        }
        if wait != WAIT_OBJECT_0 {
            return Err(io::Error::last_os_error());
        }
        // 等待被其它事件唤醒时保持原 IRP；只有完成后才复用缓冲区。
        let completed = unsafe {
            GetOverlappedResult(self.handle.as_raw_handle(), &input.overlapped, &mut size, 0)
        };
        input.pending = false;
        if completed == 0 {
            return Err(io::Error::last_os_error());
        }
        if size != input.bytes.len() as u32 {
            return Err(io::Error::other(i18n!(
                err_device_dualsense_length,
                size = size
            )));
        }
        InputReport::from_bytes(input.bytes).map(Some)
    }
}

impl PhysicalMetadata {
    /// 公共隔离流程完成 USB 重连后，重试取得本实例的独占输入句柄。
    pub fn acquire(&self) -> io::Result<Physical> {
        let deadline = Instant::now() + Duration::from_secs(10);
        let handle = loop {
            match open_exclusive(&self.path) {
                Ok(handle) => break handle,
                Err(error)
                    if Instant::now() < deadline
                        && matches!(error.raw_os_error(), Some(2 | 3 | 32 | 1167)) =>
                {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(error) => return Err(error),
            }
        };
        let handle = Arc::new(handle);
        let input_event = own_handle(unsafe { CreateEventW(null(), 1, 0, null()) })?;
        Ok(Physical {
            control: Mutex::new(PhysicalControl {
                handle: Arc::clone(&handle),
            }),
            handle,
            input_event,
            input: Box::new(PendingInput {
                bytes: [0; 64],
                overlapped: unsafe { std::mem::zeroed() },
                pending: false,
            }),
            descriptor: self.descriptor.clone(),
            instance_id: self.instance_id.clone(),
        })
    }
}

impl Drop for Physical {
    fn drop(&mut self) {
        if self.input.pending {
            let mut size = 0;
            // 即使句柄还有控制线程引用，也先结束读取，才能释放其独立缓冲区。
            unsafe {
                CancelIoEx(self.handle.as_raw_handle(), &self.input.overlapped);
                GetOverlappedResult(
                    self.handle.as_raw_handle(),
                    &self.input.overlapped,
                    &mut size,
                    1,
                );
            }
        }
    }
}

// Windows SDK hidclass.h 的 HID_OUT_CTL_CODE(100) / HID_IN_CTL_CODE(100)。
const IOCTL_HID_GET_FEATURE: u32 = 0x000b_0192;
const IOCTL_HID_SET_FEATURE: u32 = 0x000b_0191;
const CONTROL_TIMEOUT_MS: u32 = 1000;

pub(super) struct PhysicalControl {
    handle: Arc<OwnedHandle>,
}

fn open_exclusive(path: &CStr) -> io::Result<OwnedHandle> {
    let path: Vec<u16> = path
        .to_str()
        .map_err(io::Error::other)?
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let handle = unsafe {
        CreateFileW(
            path.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            0,
            null(),
            OPEN_EXISTING,
            FILE_FLAG_OVERLAPPED,
            null_mut(),
        )
    };
    own_handle(handle)
}

impl PhysicalControl {
    pub fn write(&self, bytes: &[u8]) -> io::Result<usize> {
        let length = report_length(bytes)?;
        self.perform(|overlapped, transferred| unsafe {
            WriteFile(
                self.handle.as_raw_handle(),
                bytes.as_ptr(),
                length,
                transferred,
                overlapped,
            )
        })
    }

    pub fn get_feature_report(&self, bytes: &mut [u8]) -> io::Result<usize> {
        let length = report_length(bytes)?;
        self.perform(|overlapped, transferred| unsafe {
            DeviceIoControl(
                self.handle.as_raw_handle(),
                IOCTL_HID_GET_FEATURE,
                bytes.as_ptr().cast(),
                length,
                bytes.as_mut_ptr().cast(),
                length,
                transferred,
                overlapped,
            )
        })
    }

    pub fn send_feature_report(&self, bytes: &[u8]) -> io::Result<()> {
        let length = report_length(bytes)?;
        self.perform(|overlapped, transferred| unsafe {
            DeviceIoControl(
                self.handle.as_raw_handle(),
                IOCTL_HID_SET_FEATURE,
                bytes.as_ptr().cast(),
                length,
                null_mut(),
                0,
                transferred,
                overlapped,
            )
        })?;
        Ok(())
    }

    fn perform(
        &self,
        operation: impl FnOnce(*mut OVERLAPPED, *mut u32) -> i32,
    ) -> io::Result<usize> {
        let event = own_handle(unsafe { CreateEventW(null(), 1, 0, null()) })?;
        perform(&self.handle, &event, CONTROL_TIMEOUT_MS, operation)
    }
}

fn perform(
    handle: &OwnedHandle,
    event: &OwnedHandle,
    timeout_ms: u32,
    operation: impl FnOnce(*mut OVERLAPPED, *mut u32) -> i32,
) -> io::Result<usize> {
    let mut overlapped = OVERLAPPED {
        hEvent: event.as_raw_handle(),
        ..Default::default()
    };
    let mut transferred = 0;
    if operation(&mut overlapped, &mut transferred) == 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(ERROR_IO_PENDING as i32) {
            return Err(error);
        }
        let wait = unsafe { WaitForSingleObject(event.as_raw_handle(), timeout_ms) };
        if wait != WAIT_OBJECT_0 {
            let error = if wait == WAIT_TIMEOUT {
                io::Error::new(io::ErrorKind::TimedOut, i18n!(err_device_request_timeout))
            } else {
                io::Error::last_os_error()
            };
            // 取消只表示请求已提交；IRP 真正结束前不能释放缓冲区和 OVERLAPPED。
            unsafe {
                CancelIoEx(handle.as_raw_handle(), &overlapped);
                GetOverlappedResult(handle.as_raw_handle(), &overlapped, &mut transferred, 1);
            }
            return Err(error);
        }
    }
    if unsafe { GetOverlappedResult(handle.as_raw_handle(), &overlapped, &mut transferred, 0) } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(transferred as usize)
}

fn report_length(bytes: &[u8]) -> io::Result<u32> {
    if bytes.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            i18n!(err_device_report_id),
        ));
    }
    bytes
        .len()
        .try_into()
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, i18n!(err_device_report_length)))
}

fn own_handle(handle: HANDLE) -> io::Result<OwnedHandle> {
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        Err(io::Error::last_os_error())
    } else {
        // 只接管本模块新建的句柄，交给 OwnedHandle 唯一关闭。
        Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use windows_sys::Win32::{
        Storage::FileSystem::PIPE_ACCESS_INBOUND,
        System::{
            Pipes::{ConnectNamedPipe, CreateNamedPipeW},
            Threading::SetEvent,
        },
    };

    #[test]
    fn wake_preserves_pending_read_and_drop_finishes_cancellation() {
        let path = format!(r"\\.\pipe\padnorm-hid-test-{}", std::process::id());
        let name: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
        let handle = own_handle(unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_INBOUND | FILE_FLAG_OVERLAPPED,
                0,
                1,
                4096,
                4096,
                0,
                null(),
            )
        })
        .unwrap();
        let mut client = std::fs::OpenOptions::new().write(true).open(path).unwrap();
        let _ = unsafe { ConnectNamedPipe(handle.as_raw_handle(), null_mut()) };
        let handle = Arc::new(handle);
        let event = own_handle(unsafe { CreateEventW(null(), 1, 0, null()) }).unwrap();
        let wake = own_handle(unsafe { CreateEventW(null(), 1, 1, null()) }).unwrap();
        let mut physical = Physical {
            control: Mutex::new(PhysicalControl {
                handle: Arc::clone(&handle),
            }),
            handle,
            input_event: event,
            input: Box::new(PendingInput {
                bytes: [0; 64],
                overlapped: unsafe { std::mem::zeroed() },
                pending: false,
            }),
            descriptor: vec![],
            instance_id: "test".into(),
        };
        assert!(
            physical
                .read_with_wake(wake.as_raw_handle())
                .unwrap()
                .is_none()
        );
        assert!(physical.input.pending);
        let pending = &physical.input.overlapped as *const _;
        for _ in 0..3 {
            assert!(
                physical
                    .read_with_wake(wake.as_raw_handle())
                    .unwrap()
                    .is_none()
            );
            assert_eq!(pending, &physical.input.overlapped as *const _);
            assert!(physical.input.pending);
        }
        unsafe {
            ResetEvent(wake.as_raw_handle());
        }
        let mut bytes = [0; 64];
        bytes[0] = 1;
        client.write_all(&bytes).unwrap();
        assert_eq!(
            unsafe { WaitForSingleObject(physical.input_event.as_raw_handle(), 250) },
            WAIT_OBJECT_0
        );
        // 输入和插件事件同时就绪时，优先完成真实报告。
        unsafe {
            SetEvent(wake.as_raw_handle());
        }
        assert_eq!(
            physical
                .read_with_wake(wake.as_raw_handle())
                .unwrap()
                .unwrap()
                .as_bytes(),
            &bytes
        );
        assert!(!physical.input.pending);
        unsafe {
            SetEvent(wake.as_raw_handle());
        }
        assert!(
            physical
                .read_with_wake(wake.as_raw_handle())
                .unwrap()
                .is_none()
        );
        let started = Instant::now();
        drop(physical);
        assert!(started.elapsed() < Duration::from_millis(100));
    }
}
