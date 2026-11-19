//! DualSense 共用 HID 机制：实体元数据、异步读写、控制请求与取消；协议转换交给连接模块。

use std::{
    ffi::{CStr, c_void},
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::{self, null, null_mut},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Devices::HumanInterfaceDevice::{HidD_FlushQueue, HidD_SetNumInputBuffers},
    Foundation::{
        ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
        WAIT_TIMEOUT,
    },
    Storage::FileSystem::{
        CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
        ReadFile, WriteFile,
    },
    System::{
        IO::{CancelIoEx, DeviceIoControl, GetOverlappedResult, OVERLAPPED},
        Threading::{CreateEventW, ResetEvent, WaitForMultipleObjects, WaitForSingleObject},
    },
};

use super::{InputReport, bluetooth};
use crate::mapping::gamepad::{device::Transport, outputs::dualsense::RawCallbacks};

impl Transport {
    fn input_length(self) -> usize {
        match self {
            Self::Usb => 64,
            Self::Bluetooth => 78,
        }
    }
}

pub(crate) struct Physical {
    pub transport: Transport,
    handle: Arc<OwnedHandle>,
    input_event: OwnedHandle,
    input: Box<PendingInput>,
    pub(super) control: Mutex<PhysicalControl>,
    pub instance_id: String,
}

struct PendingInput {
    bytes: [u8; 78],
    overlapped: OVERLAPPED,
    pending: bool,
}

impl Physical {
    pub(in crate::mapping::gamepad) fn raw_callbacks(&self) -> RawCallbacks {
        RawCallbacks {
            user: ptr::from_ref(&self.control).cast_mut().cast(),
            output,
            get_feature,
            set_feature,
        }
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

    pub(crate) fn read_with_wake(&mut self, wake: HANDLE) -> io::Result<Option<InputReport>> {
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
                    self.transport.input_length() as u32,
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
        let expected = self.transport.input_length();
        if size != expected as u32 {
            return Err(io::Error::other(i18n!(
                err_device_dualsense_length,
                size = size,
                expected = expected
            )));
        }
        match self.transport {
            Transport::Usb => InputReport::from_bytes(input.bytes[..64].try_into().unwrap()),
            Transport::Bluetooth => bluetooth::decode_input(&input.bytes),
        }
        .map(Some)
    }
}

impl Physical {
    /// 公共隔离流程完成 USB 重连后，重试取得本实例的独占输入句柄。
    pub(super) fn open(
        path: &CStr,
        transport: Transport,
        instance_id: String,
        bluetooth: Option<bluetooth::Control>,
    ) -> io::Result<Self> {
        let deadline = Instant::now() + Duration::from_secs(10);
        let handle = loop {
            match open_device(path, transport) {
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
        Ok(Self {
            transport,
            control: Mutex::new(PhysicalControl {
                io: HidControl {
                    handle: Arc::clone(&handle),
                },
                bluetooth,
            }),
            handle,
            input_event,
            input: Box::new(PendingInput {
                bytes: [0; 78],
                overlapped: unsafe { std::mem::zeroed() },
                pending: false,
            }),
            instance_id,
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
    io: HidControl,
    bluetooth: Option<bluetooth::Control>,
}

/// 两种连接共用同一套 Windows HID 控制 I/O，不解释报告内容。
pub(super) struct HidControl {
    handle: Arc<OwnedHandle>,
}

fn open_device(path: &CStr, transport: Transport) -> io::Result<OwnedHandle> {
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
            if transport == Transport::Usb {
                0
            } else {
                FILE_SHARE_READ | FILE_SHARE_WRITE
            },
            null(),
            OPEN_EXISTING,
            FILE_FLAG_OVERLAPPED,
            null_mut(),
        )
    };
    own_handle(handle)
}

impl PhysicalControl {
    pub fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        match &mut self.bluetooth {
            Some(control) => control.write(&self.io, bytes),
            None => self.io.write(bytes),
        }
    }

    pub fn get_feature_report(&self, bytes: &mut [u8]) -> io::Result<usize> {
        match &self.bluetooth {
            Some(control) => control.get_feature_report(&self.io, bytes),
            None => self.io.get_feature_report(bytes),
        }
    }

    pub fn send_feature_report(&self, bytes: &[u8]) -> io::Result<()> {
        match &self.bluetooth {
            Some(control) => control.send_feature_report(&self.io, bytes),
            None => self.io.send_feature_report(bytes),
        }
    }
}

impl HidControl {
    pub(super) fn write(&self, bytes: &[u8]) -> io::Result<usize> {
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

    pub(super) fn get_feature_report(&self, bytes: &mut [u8]) -> io::Result<usize> {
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

    pub(super) fn send_feature_report(&self, bytes: &[u8]) -> io::Result<()> {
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

unsafe fn control<'a>(user: *mut c_void) -> &'a Mutex<PhysicalControl> {
    unsafe { &*user.cast::<Mutex<PhysicalControl>>() }
}

unsafe extern "C" fn output(user: *mut c_void, data: *const u8, length: u32) -> i32 {
    // Rust panic 不跨 C ABI；失败原样变成 USB 错误，绝不伪报成功。
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let bytes = unsafe { std::slice::from_raw_parts(data, length as usize) };
        let Ok(mut device) = (unsafe { control(user) }).lock() else {
            return -5;
        };
        match device.write(bytes) {
            Ok(n) if n == bytes.len() => 0,
            _ => -5,
        }
    }))
    .unwrap_or(-5)
}
unsafe extern "C" fn get_feature(user: *mut c_void, id: u8, data: *mut u8, capacity: u32) -> i32 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if capacity == 0 {
            return -32;
        }
        let bytes = unsafe { std::slice::from_raw_parts_mut(data, capacity as usize) };
        bytes[0] = id;
        let Ok(device) = (unsafe { control(user) }).lock() else {
            return -5;
        };
        match device.get_feature_report(bytes) {
            Ok(n) if n <= bytes.len() => n as i32,
            _ => -32,
        }
    }))
    .unwrap_or(-5)
}
unsafe extern "C" fn set_feature(user: *mut c_void, data: *const u8, length: u32) -> i32 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let bytes = unsafe { std::slice::from_raw_parts(data, length as usize) };
        let Ok(device) = (unsafe { control(user) }).lock() else {
            return -5;
        };
        match device.send_feature_report(bytes) {
            Ok(()) => 0,
            _ => -32,
        }
    }))
    .unwrap_or(-5)
}

#[cfg(test)]
#[path = "../../../../../tests/src/mapping/gamepad/discovery/dualsense/physical_test.rs"]
mod tests;
