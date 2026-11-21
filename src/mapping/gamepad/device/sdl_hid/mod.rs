//! DualSense 原包使用 SDL HID 持有，虚拟 USB 端接收完整报告与反馈回调。

mod bluetooth;

#[cfg(test)]
#[path = "../../../../../tests/src/mapping/gamepad/device/sdl_hid/mod_test.rs"]
mod tests;

use std::{
    ffi::{CStr, CString, c_char, c_void},
    io,
    path::Path,
    ptr::NonNull,
    sync::{Arc, Mutex, TryLockError},
    time::{Duration, Instant},
};

use sdl3_sys::{gamepad::SDL_GAMEPAD_TYPE_PS5, hidapi::*};

use super::{Transport, sdl::sdl_api};
use crate::mapping::gamepad::{
    discovery::{self, Connection, DeviceInfo, windows::Interface},
    outputs::dualsense::{RawCallbacks, Report},
};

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
            devices: Vec::new(),
            changes: 0,
            next_scan: Instant::now(),
            revision: 0,
        })
    }

    /// 返回当前清单及其代数；清单内容变化时代数递增，调用方据此跳过无变化时的重建。
    pub(super) fn devices(&mut self) -> (&[DeviceInfo], u64) {
        let now = Instant::now();
        let changes = unsafe { (self.api.changes)() };
        if now >= self.next_scan && (changes == 0 || changes != self.changes) {
            let devices = self.enumerate();
            if devices != self.devices {
                self.devices = devices;
                self.revision += 1;
            }
            self.changes = changes;
            self.next_scan = now + Duration::from_millis(300);
        }
        (&self.devices, self.revision)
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
            let Interface::Physical(arrival) = discovery::windows::physical_interface(&path) else {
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
        let handle = retry_open(timeout, || {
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
            return Err(io::Error::other(i18n!(err_device_hid_descriptor)));
        }
        descriptor.truncate(size);
        let bluetooth = if transport == Transport::Bluetooth {
            let codec = bluetooth::Control::from_descriptor(&descriptor)?;
            let mut firmware = [0; 64];
            firmware[0] = 0x20;
            codec.get_feature_report(&hid, &mut firmware)?;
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

fn retry_open<T>(timeout: Duration, mut open: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let deadline = Instant::now() + timeout;
    loop {
        let result = open();
        let remaining = deadline.saturating_duration_since(Instant::now());
        if result.is_ok() || remaining.is_zero() {
            return result;
        }
        std::thread::sleep(remaining.min(Duration::from_millis(50)));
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
            Err(TryLockError::Poisoned(_)) => {
                Err(io::Error::other(i18n!(err_device_dualsense_report)))
            }
        }
    }

    pub(super) fn start_input(&self, timeout: Duration) -> io::Result<Option<Report>> {
        let lock = || {
            self.0
                .lock()
                .map_err(|_| io::Error::other(i18n!(err_device_dualsense_report)))
        };
        let bluetooth = lock()?.bluetooth.is_some();
        // 虚拟端已经可以请求反馈；锁内只做非阻塞读，等待在锁外进行，回调不被饿死。
        fresh_report(timeout, bluetooth, |bytes, wait| {
            lock()?.read_bytes(bytes, wait)
        })
    }
}

fn fresh_report(
    timeout: Duration,
    bluetooth: bool,
    mut read: impl FnMut(&mut [u8], i32) -> io::Result<usize>,
) -> io::Result<Option<Report>> {
    let deadline = Instant::now() + timeout;
    let mut bytes = [0; 78];
    // 虚拟端就绪后丢弃积压的报告；短包也算已读，只有返回 0 表示暂无报告。
    loop {
        if Instant::now() >= deadline {
            return Ok(None);
        }
        if read(&mut bytes, 0)? == 0 {
            break;
        }
    }
    while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
        let length = read(&mut bytes, 0)?;
        if length == 0 {
            std::thread::sleep(remaining.min(Duration::from_millis(1)));
            continue;
        }
        if let Some(report) = decode_report(&bytes[..length], bluetooth)? {
            return Ok(Some(report));
        }
    }
    Ok(None)
}

fn decode_report(bytes: &[u8], bluetooth: bool) -> io::Result<Option<Report>> {
    match bytes.first() {
        None => Ok(None),
        // 蓝牙启用完整报告前，驱动可能已收到一份普通短报告。
        Some(0x01) if bluetooth => Ok(None),
        Some(_) if bluetooth => bluetooth::decode_input(bytes).map(Some),
        Some(_) => {
            let bytes = bytes.try_into().map_err(|_| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    i18n!(err_device_dualsense_report),
                )
            })?;
            Report::from_bytes(bytes).map(Some)
        }
    }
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
            Some(codec) => codec.get_feature_report(&self.hid, bytes),
            None => self.hid.get_feature_report(bytes),
        }
    }

    fn send_feature_report(&self, bytes: &[u8]) -> io::Result<()> {
        match &self.bluetooth {
            Some(codec) => codec.send_feature_report(&self.hid, bytes),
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
