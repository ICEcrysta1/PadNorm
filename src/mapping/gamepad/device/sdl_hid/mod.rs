//! DualSense 原包使用 SDL HID 持有，虚拟 USB 端接收完整报告与反馈回调。

mod bluetooth;

#[cfg(test)]
#[path = "../../../../../tests/src/mapping/gamepad/device/sdl_hid/mod_test.rs"]
mod tests;

use crate::mapping::gamepad::DeviceError;
use std::ffi::CStr;
use std::ffi::CString;
use std::ffi::c_char;
use std::ffi::c_void;
use std::io;
use std::path::Path;
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::TryLockError;
use std::time::Duration;
use std::time::Instant;

use sdl3_sys::gamepad::SDL_GAMEPAD_TYPE_PS5;
use sdl3_sys::hidapi::*;

use super::RawCallbacks;
use super::Transport;
use super::sdl::sdl_api;
use crate::mapping::gamepad::discovery;
use crate::mapping::gamepad::discovery::Connection;
use crate::mapping::gamepad::discovery::DeviceInfo;
use crate::mapping::gamepad::discovery::windows;
use crate::mapping::gamepad::discovery::windows::Interface;
use crate::mapping::gamepad::inputs::Report;
use crate::mapping::gamepad::inputs::ReportError;

sdl_api! { Api {
    init: SDL_hid_init() -> i32;
    exit: SDL_hid_exit() -> i32;
    changes: SDL_hid_device_change_count() -> u32;
    enumerate: SDL_hid_enumerate(u16, u16) -> *mut SDL_hid_device_info;
    free_enumeration: SDL_hid_free_enumeration(*mut SDL_hid_device_info);
    open: SDL_hid_open_path(*const c_char) -> *mut SDL_hid_device;
    close: SDL_hid_close(*mut SDL_hid_device) -> i32;
    descriptor: SDL_hid_get_report_descriptor(*mut SDL_hid_device, *mut u8, usize) -> i32;
    read: SDL_hid_read_timeout(*mut SDL_hid_device, *mut u8, usize, i32) -> i32;
    write: SDL_hid_write(*mut SDL_hid_device, *const u8, usize) -> i32;
    get_feature: SDL_hid_get_feature_report(*mut SDL_hid_device, *mut u8, usize) -> i32;
    set_feature: SDL_hid_send_feature_report(*mut SDL_hid_device, *const u8, usize) -> i32;
    error: SDL_GetError() -> *const c_char;
} }

impl Api {
    fn error(&self) -> io::Error {
        io::Error::other(
            unsafe { CStr::from_ptr((self.error)()) }
                .to_string_lossy()
                .into_owned(),
        )
    }
}

impl Drop for Api {
    fn drop(&mut self) {
        unsafe { (self.exit)() };
    }
}

pub(super) struct HidBackend {
    api: Arc<Api>,
    candidates: Vec<DeviceInfo>,
    devices: Vec<DeviceInfo>,
    changes: u32,
    next_scan: Instant,
    revision: u64,
}

impl HidBackend {
    pub(super) fn load(library: &Path) -> io::Result<Self> {
        let api = Api::load(library)?;
        if unsafe { (api.init)() } < 0 {
            return Err(api.error());
        }
        Ok(Self {
            api: Arc::new(api),
            candidates: Vec::new(),
            devices: Vec::new(),
            changes: 0,
            next_scan: Instant::now(),
            revision: 0,
        })
    }

    /// 返回在线清单、代数以及活动蓝牙设备是否已断开。
    pub(super) fn devices(&mut self, active_bluetooth: Option<&str>) -> (&[DeviceInfo], u64, bool) {
        let now = Instant::now();
        if now < self.next_scan {
            return (&self.devices, self.revision, false);
        }
        self.next_scan = now + Duration::from_millis(300);
        let changes = unsafe { (self.api.changes)() };
        if changes == 0 || changes != self.changes {
            self.candidates = self.enumerate();
            self.changes = changes;
        }
        let disconnected = self.refresh_devices(active_bluetooth, windows::bluetooth_disconnected);
        (&self.devices, self.revision, disconnected)
    }

    fn refresh_devices(
        &mut self,
        active_bluetooth: Option<&str>,
        bluetooth_disconnected: impl Fn(&str) -> bool,
    ) -> bool {
        let disconnected = active_bluetooth.is_some_and(&bluetooth_disconnected);
        // 保留 SDL 候选，蓝牙重连后可直接恢复同一个未重新枚举的 HID 实例。
        let devices: Vec<_> = self
            .candidates
            .iter()
            .filter(|device| {
                if device.connection != Connection::Wireless {
                    return true;
                }
                if active_bluetooth == Some(device.id.as_str()) {
                    return !disconnected;
                }
                !bluetooth_disconnected(&device.id)
            })
            .cloned()
            .collect();
        if devices != self.devices {
            self.devices = devices;
            self.revision += 1;
        }
        disconnected
    }

    fn enumerate(&self) -> Vec<DeviceInfo> {
        let list = unsafe { (self.api.enumerate)(0x054c, 0) };
        let mut devices = Vec::<DeviceInfo>::new();
        let mut node = list;
        while let Some(info) = unsafe { node.as_ref() } {
            node = info.next;
            let Some(model) =
                discovery::model(info.vendor_id, info.product_id, SDL_GAMEPAD_TYPE_PS5)
            else {
                continue;
            };
            if info.usage_page != 1 || info.usage != 5 || info.path.is_null() {
                continue;
            }
            let path = unsafe { CStr::from_ptr(info.path) }.to_string_lossy();
            let connection = match info.bus_type {
                _ if path.to_ascii_lowercase().contains("&mi_03") => Connection::Wired,
                SDL_HID_API_BUS_BLUETOOTH => Connection::Wireless,
                _ => continue,
            };
            let Interface::Physical(arrival) = windows::physical_interface(&path) else {
                continue;
            };
            if devices
                .iter()
                .any(|device| device.id.eq_ignore_ascii_case(&path))
            {
                continue;
            }
            devices.push(DeviceInfo {
                id: path.into_owned(),
                arrival,
                model: Some(model),
                name: model.name.to_owned(),
                connection,
                can_takeover: true,
                capabilities: model.input_capabilities(),
            });
        }
        if !list.is_null() {
            unsafe { (self.api.free_enumeration)(list) };
        }
        devices
    }

    pub(super) fn open(
        &self,
        path: &str,
        transport: Transport,
    ) -> io::Result<(Box<Control>, Vec<u8>)> {
        let path = CString::new(path)?;
        // SDL 只提供打开失败的错误文本。USB 重枚举时，在限定时间内重试同一个接口。
        let timeout = match transport {
            Transport::Usb => Duration::from_secs(10),
            Transport::Bluetooth => Duration::ZERO,
        };
        let handle = crate::wait::retry(timeout, Duration::from_millis(50), || {
            NonNull::new(unsafe { (self.api.open)(path.as_ptr()) }).ok_or_else(|| self.api.error())
        })?;
        let hid = HidDevice {
            api: self.api.clone(),
            handle,
        };
        let mut descriptor = vec![0; 4096];
        let size = unsafe {
            (hid.api.descriptor)(handle.as_ptr(), descriptor.as_mut_ptr(), descriptor.len())
        };
        let size = hid.count(size)?;
        if size == 0 || size >= descriptor.len() {
            return Err(io::Error::other(DeviceError::HidDescriptor));
        }
        descriptor.truncate(size);
        let bluetooth = if transport == Transport::Bluetooth {
            let codec = bluetooth::Control::from_descriptor(&descriptor, |bytes| {
                hid.get_feature_report(bytes)
            })?;
            descriptor.clear();
            Some(codec)
        } else {
            None
        };
        Ok((
            Box::new(Control(Mutex::new(Endpoint { hid, bluetooth }))),
            descriptor,
        ))
    }
}

struct HidDevice {
    api: Arc<Api>,
    handle: NonNull<SDL_hid_device>,
}

// 读写通过 Control 的同一把锁串行，虚拟输出注销回调后才关闭 SDL 句柄。
unsafe impl Send for HidDevice {}

impl Drop for HidDevice {
    fn drop(&mut self) {
        unsafe { (self.api.close)(self.handle.as_ptr()) };
    }
}

impl HidDevice {
    fn count(&self, result: i32) -> io::Result<usize> {
        usize::try_from(result).map_err(|_| self.api.error())
    }

    fn write(&self, bytes: &[u8]) -> io::Result<usize> {
        self.count(unsafe { (self.api.write)(self.handle.as_ptr(), bytes.as_ptr(), bytes.len()) })
    }

    fn get_feature_report(&self, bytes: &mut [u8]) -> io::Result<usize> {
        self.count(unsafe {
            (self.api.get_feature)(self.handle.as_ptr(), bytes.as_mut_ptr(), bytes.len())
        })
    }

    fn send_feature_report(&self, bytes: &[u8]) -> io::Result<()> {
        let result =
            unsafe { (self.api.set_feature)(self.handle.as_ptr(), bytes.as_ptr(), bytes.len()) };
        self.count(result).map(|_| ())
    }
}

pub(super) struct Control(Mutex<Endpoint>);

impl Control {
    pub(super) fn callbacks(&self) -> RawCallbacks {
        RawCallbacks {
            user: std::ptr::from_ref(&self.0).cast_mut().cast(),
            output,
            get_feature,
            set_feature,
        }
    }

    pub(super) fn read(&self) -> io::Result<Option<Report>> {
        match self.0.try_lock() {
            Ok(control) => {
                let mut bytes = [0; 78];
                let length = control.read_bytes(&mut bytes, 0)?;
                decode_report(&bytes[..length], control.bluetooth.is_some())
            }
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Poisoned(_)) => Err(io::Error::other(ReportError)),
        }
    }

    pub(super) fn start_input(&self, timeout: Duration) -> io::Result<Option<Report>> {
        let lock = || self.0.lock().map_err(|_| io::Error::other(ReportError));
        let bluetooth = lock()?.bluetooth.is_some();
        // 锁内只做非阻塞读，给已经挂接的有线虚拟端留出处理反馈的时间。
        fresh_report(timeout, bluetooth, |bytes, wait| {
            lock()?.read_bytes(bytes, wait)
        })
    }
}

/// 丢弃积压后读取首个完整报告，仅在没有报告时短暂等待。
fn fresh_report(
    timeout: Duration,
    bluetooth: bool,
    mut read: impl FnMut(&mut [u8], i32) -> io::Result<usize>,
) -> io::Result<Option<Report>> {
    let deadline = Instant::now() + timeout;
    let mut bytes = [0; 78];
    // 创建虚拟端后丢弃积压的报告；短包也算已读，只有返回 0 表示暂无报告。
    loop {
        if Instant::now() >= deadline {
            return Ok(None);
        }
        if read(&mut bytes, 0)? == 0 {
            break;
        }
    }
    while Instant::now() < deadline {
        let length = read(&mut bytes, 0)?;
        if length == 0 {
            let interval = Duration::from_millis(1);
            crate::wait::pause(deadline.min(Instant::now() + interval), interval, || false);
        } else if let Some(report) = decode_report(&bytes[..length], bluetooth)? {
            return Ok(Some(report));
        }
    }
    Ok(None)
}

fn decode_report(bytes: &[u8], bluetooth: bool) -> io::Result<Option<Report>> {
    if bluetooth {
        return Ok(bluetooth::decode_input(bytes));
    }
    if bytes.is_empty() {
        return Ok(None);
    }
    let bytes = bytes
        .try_into()
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, ReportError))?;
    Report::from_bytes(bytes).map(Some)
}

struct Endpoint {
    hid: HidDevice,
    bluetooth: Option<bluetooth::Control>,
}

impl Endpoint {
    fn read_bytes(&self, bytes: &mut [u8], timeout_ms: i32) -> io::Result<usize> {
        self.hid.count(unsafe {
            (self.hid.api.read)(
                self.hid.handle.as_ptr(),
                bytes.as_mut_ptr(),
                bytes.len(),
                timeout_ms,
            )
        })
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        match &mut self.bluetooth {
            Some(codec) => codec.write(&self.hid, bytes),
            None => self.hid.write(bytes),
        }
    }

    fn get_feature_report(&self, bytes: &mut [u8]) -> io::Result<usize> {
        match &self.bluetooth {
            Some(codec) => {
                codec.get_feature_report(bytes, |report| self.hid.get_feature_report(report))
            }
            None => self.hid.get_feature_report(bytes),
        }
    }

    fn send_feature_report(&mut self, bytes: &[u8]) -> io::Result<()> {
        match &mut self.bluetooth {
            Some(codec) => {
                codec.send_feature_report(bytes, |report| self.hid.send_feature_report(report))
            }
            None => self.hid.send_feature_report(bytes),
        }
    }
}

unsafe fn control<'a>(user: *mut c_void) -> &'a Mutex<Endpoint> {
    unsafe { &*user.cast::<Mutex<Endpoint>>() }
}

unsafe extern "C" fn output(user: *mut c_void, data: *const u8, length: u32) -> i32 {
    // Rust panic 不跨 C ABI；失败原样变成 USB 错误，绝不伪报成功。
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if data.is_null() || length == 0 {
            return -32;
        }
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
        if data.is_null() || capacity == 0 || capacity > i32::MAX as u32 {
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
        if data.is_null() || length == 0 {
            return -32;
        }
        let bytes = unsafe { std::slice::from_raw_parts(data, length as usize) };
        let Ok(mut device) = (unsafe { control(user) }).lock() else {
            return -5;
        };
        match device.send_feature_report(bytes) {
            Ok(()) => 0,
            _ => -32,
        }
    }))
    .unwrap_or(-5)
}
