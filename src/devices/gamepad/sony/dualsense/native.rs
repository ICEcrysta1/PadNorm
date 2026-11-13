//! 项目自己的 raw HID 扩展 ABI；官方分发 DLL 不包含这些导出。

use std::{ffi::c_void, io, path::Path, ptr, sync::Mutex};

use super::{
    InputReport,
    physical::{Physical, PhysicalControl},
};
use crate::devices::gamepad::{BackendDefinition, DeviceDefinition, Transport, UsbIpServer};

type Output = unsafe extern "C" fn(*mut c_void, *const u8, u32) -> i32;
type GetFeature = unsafe extern "C" fn(*mut c_void, u8, *mut u8, u32) -> i32;
type SetFeature = unsafe extern "C" fn(*mut c_void, *const u8, u32) -> i32;
type CreateRaw = unsafe extern "C" fn(
    usize,
    *mut usize,
    u32,
    u8,
    *const u8,
    u32,
    u32,
    u8,
    *mut c_void,
    Output,
    GetFeature,
    SetFeature,
) -> u8;
type Submit = unsafe extern "C" fn(usize, *const u8, u32) -> u8;
type RemoveDevice = unsafe extern "C" fn(usize) -> u8;

pub(super) struct NativeDevice {
    server: UsbIpServer,
    device: usize,
    submit: Submit,
    remove_device: RemoveDevice,
}

impl NativeDevice {
    /// physical 必须稳定存放，且存活到 NativeDevice 完成 Drop。
    pub unsafe fn open(
        path: &Path,
        port: u16,
        model: &DeviceDefinition,
        physical: &Physical,
    ) -> io::Result<Self> {
        let BackendDefinition::DualSense(usb) = &model.backend else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                i18n!(err_device_dualsense_backend),
            ));
        };
        let server = UsbIpServer::load(path)?;
        let library = &server.library;
        // 先验证所有符号，再开始创建资源；加载失败也不卸载已启动的 Go runtime。
        let create_raw: CreateRaw = unsafe {
            *library
                .get(usb.raw_create_symbol)
                .map_err(io::Error::other)?
        };
        let mut device = Self {
            submit: unsafe {
                *library
                    .get(b"SubmitDualSenseEdgeRawInput\0")
                    .map_err(io::Error::other)?
            },
            remove_device: unsafe {
                *library
                    .get(b"RemoveDualSenseDevice\0")
                    .map_err(io::Error::other)?
            },
            server,
            device: 0,
        };
        device.server.start(port)?;
        // 蓝牙无实体USB端点，虚拟端点按1ms轮询；USB保留型号原有参数。
        let (speed, interval) = if physical.transport == Transport::Bluetooth {
            (2, 1)
        } else {
            (usb.usb_speed, usb.usb_interval)
        };
        if unsafe {
            create_raw(
                device.server.handle,
                &mut device.device,
                device.server.bus,
                1,
                physical.descriptor.as_ptr(),
                physical.descriptor.len() as u32,
                speed,
                interval,
                ptr::from_ref(&physical.control).cast_mut().cast(),
                output,
                get_feature,
                set_feature,
            )
        } == 0
        {
            return Err(io::Error::other(i18n!(err_device_raw_attach, model.name)));
        }
        Ok(device)
    }

    pub fn submit(&self, report: &InputReport) -> io::Result<()> {
        if unsafe { (self.submit)(self.device, report.as_bytes().as_ptr(), 64) } == 0 {
            return Err(io::Error::other(i18n!(err_device_raw_queue)));
        }
        Ok(())
    }
}

impl Drop for NativeDevice {
    fn drop(&mut self) {
        // 原生库关闭队列并等待回调退出后，调用方才可释放 Physical。
        if self.device != 0 {
            unsafe {
                (self.remove_device)(self.device);
            }
        }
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
