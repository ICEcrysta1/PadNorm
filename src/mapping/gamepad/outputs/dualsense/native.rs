//! DualSense 共用虚拟 USB 输出：raw HID 扩展 ABI、输入提交及实体控制回调。

use crate::mapping::gamepad::DeviceError;
use std::ffi::c_void;
use std::io;
use std::path::Path;

use crate::mapping::gamepad::device::HidGetFeature;
use crate::mapping::gamepad::device::HidOutput;
use crate::mapping::gamepad::device::HidSetFeature;
use crate::mapping::gamepad::device::RawCallbacks;
use crate::mapping::gamepad::device::Transport;
use crate::mapping::gamepad::device::models::DeviceDefinition;
use crate::mapping::gamepad::device::models::DeviceKind;
use crate::mapping::gamepad::inputs::Report;
use crate::mapping::gamepad::outputs::viiper::UsbIpServer;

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
    HidOutput,
    HidGetFeature,
    HidSetFeature,
) -> u8;
type Submit = unsafe extern "C" fn(usize, *const u8, u32) -> u8;
type Attach = unsafe extern "C" fn(usize) -> u8;
type RemoveDevice = unsafe extern "C" fn(usize) -> u8;

pub(crate) struct NativeDevice {
    server: UsbIpServer,
    device: usize,
    submit: Submit,
    attach: Option<Attach>,
    remove_device: RemoveDevice,
}

impl NativeDevice {
    /// callbacks.user 必须保持有效，直到虚拟设备释放并结束所有回调。
    pub(in crate::mapping::gamepad) unsafe fn open(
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
                    DeviceError::DualSenseBackend,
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
            attach: if transport == Transport::Bluetooth {
                Some(unsafe {
                    *library
                        .get(b"AttachDualSenseRawDevice\0")
                        .map_err(io::Error::other)?
                })
            } else {
                None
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
                u8::from(device.attach.is_none()),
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
            return Err(io::Error::other(DeviceError::RawAttach(model.name)));
        }
        Ok(device)
    }

    pub fn attach(&self, model: &'static str) -> io::Result<()> {
        if let Some(attach) = self.attach
            && unsafe { attach(self.device) } == 0
        {
            return Err(io::Error::other(DeviceError::RawAttach(model)));
        }
        Ok(())
    }

    pub fn submit(&self, report: &Report) -> io::Result<()> {
        let bytes = report.as_bytes();
        if unsafe { (self.submit)(self.device, bytes.as_ptr(), bytes.len() as u32) } == 0 {
            return Err(io::Error::other(DeviceError::RawQueue));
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
