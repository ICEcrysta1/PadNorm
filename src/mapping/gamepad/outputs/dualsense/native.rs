//! DualSense 共用虚拟 USB 输出：raw HID 扩展 ABI、输入提交及实体控制回调。

use std::{ffi::c_void, io, path::Path};

use super::InputReport;
use crate::mapping::gamepad::{
    device::{
        Transport,
        models::{DeviceDefinition, DeviceKind},
    },
    outputs::viiper::UsbIpServer,
};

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

pub(crate) struct RawCallbacks {
    pub user: *mut c_void,
    pub output: Output,
    pub get_feature: GetFeature,
    pub set_feature: SetFeature,
}

pub(crate) struct NativeDevice {
    server: UsbIpServer,
    device: usize,
    submit: Submit,
    remove_device: RemoveDevice,
}

impl NativeDevice {
    /// callbacks.user 必须保持有效，直到虚拟设备释放并结束所有回调。
    pub unsafe fn open(
        path: &Path,
        port: u16,
        model: &DeviceDefinition,
        transport: Transport,
        descriptor: &[u8],
        callbacks: RawCallbacks,
    ) -> io::Result<Self> {
        let (symbol, usb_endpoint): (&[u8], _) = match model.kind {
            // High-speed 的 bInterval=6 对应 4ms。
            DeviceKind::DualSense5 => (b"CreateDualSenseRawDevice\0", (3, 6)),
            DeviceKind::DualSenseEdge => (b"CreateDualSenseEdgeRawDevice\0", (2, 1)),
            DeviceKind::Xbox360 => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    i18n!(err_device_dualsense_backend),
                ));
            }
        };
        // 蓝牙来源使用内置虚拟 USB 布局，端点按 1ms 轮询。
        let (speed, interval) = match transport {
            Transport::Usb => usb_endpoint,
            Transport::Bluetooth => (2, 1),
        };
        let server = UsbIpServer::load(path)?;
        let library = &server.library;
        // 先验证所有符号，再开始创建资源；加载失败也不卸载已启动的 Go runtime。
        let create_raw: CreateRaw = unsafe { *library.get(symbol).map_err(io::Error::other)? };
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
        if unsafe {
            create_raw(
                device.server.handle,
                &mut device.device,
                device.server.bus,
                1,
                descriptor.as_ptr(),
                descriptor.len() as u32,
                speed,
                interval,
                callbacks.user,
                callbacks.output,
                callbacks.get_feature,
                callbacks.set_feature,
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
        // 原生库关闭队列并等待回调退出后，调用方才可释放回调上下文。
        if self.device != 0 {
            unsafe {
                (self.remove_device)(self.device);
            }
        }
    }
}
