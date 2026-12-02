//! VIIPER 的 DualSense 与 Edge 状态接口及反馈回调。

use std::ffi::c_void;
use std::io;
use std::path::Path;
use std::ptr::null_mut;

use super::Error;
use super::Feedback;
use super::server::FeedbackTarget;
use super::server::UsbIpServer;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Contact {
    pub x: u16,
    pub y: u16,
    pub active: u8,
}

/// 与 VIIPER DSDeviceState 的字段和对齐一致。
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeviceState {
    pub sticks: [i8; 4],
    pub buttons: u32,
    pub dpad: u8,
    pub triggers: [u8; 2],
    pub contacts: [Contact; 2],
    pub gyro: [i16; 3],
    pub accel: [i16; 3],
}

#[derive(Clone, Copy, Debug)]
pub enum Model {
    Standard,
    Edge,
}

type Create = unsafe extern "C" fn(usize, *mut usize, u32, u8, u16, u16, *mut c_void) -> u8;
type Submit = unsafe extern "C" fn(usize, DeviceState) -> u8;
type RemoveDevice = unsafe extern "C" fn(usize) -> u8;
type OutputCallback = unsafe extern "C" fn(usize, u8, u8, u8, u8, u8, u8);
type SetOutput = unsafe extern "C" fn(usize, Option<OutputCallback>) -> u8;

pub struct DualSense {
    server: UsbIpServer,
    device: usize,
    submit: Submit,
    remove_device: RemoveDevice,
    feedback: Option<FeedbackTarget>,
}

impl DualSense {
    /// 挂接同型号虚拟手柄并注册反馈回调。
    ///
    /// # Safety
    ///
    /// 路径须指向采用本包所绑定 ABI 的可信 VIIPER 库。
    pub unsafe fn open(
        path: &Path,
        model: Model,
        cancel_reconnect: impl Fn(u16, u32) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let symbol: &[u8] = match model {
            Model::Standard => b"CreateDualSenseDevice\0",
            Model::Edge => b"CreateDualSenseEdgeDevice\0",
        };
        let server = unsafe { UsbIpServer::load(path, Some(Box::new(cancel_reconnect)))? };
        let library = &server.library;
        let create: Create = unsafe { *library.get(symbol).map_err(io::Error::other)? };
        let set_output: SetOutput = unsafe {
            *library
                .get(b"SetDualSenseOutputCallback\0")
                .map_err(io::Error::other)?
        };
        let mut device = Self {
            submit: unsafe {
                *library
                    .get(b"SetDualSenseDeviceState\0")
                    .map_err(io::Error::other)?
            },
            remove_device: unsafe {
                *library
                    .get(b"RemoveDualSenseDevice\0")
                    .map_err(io::Error::other)?
            },
            server,
            device: 0,
            feedback: None,
        };
        device.server.start(0)?;
        if unsafe {
            create(
                device.server.handle,
                &mut device.device,
                device.server.bus,
                1,
                0,
                0,
                null_mut(),
            )
        } == 0
        {
            return Err(io::Error::other(Error::DualSenseAttach));
        }
        device.feedback = Some(FeedbackTarget::new(device.device)?);
        if unsafe { set_output(device.device, Some(feedback)) } == 0 {
            return Err(io::Error::other(Error::DualSenseFeedback));
        }
        Ok(device)
    }

    pub fn feedback(&self) -> Feedback {
        self.feedback
            .as_ref()
            .map_or_else(Feedback::default, FeedbackTarget::latest)
    }

    pub fn submit(&self, state: DeviceState) -> io::Result<()> {
        if unsafe { (self.submit)(self.device, state) } == 0 {
            return Err(io::Error::other(Error::DualSenseSubmit));
        }
        Ok(())
    }
}

impl Drop for DualSense {
    fn drop(&mut self) {
        self.feedback.take();
        if self.device != 0 {
            unsafe { (self.remove_device)(self.device) };
        }
    }
}

unsafe extern "C" fn feedback(
    device: usize,
    small: u8,
    large: u8,
    red: u8,
    green: u8,
    blue: u8,
    _: u8,
) {
    let color = [red, green, blue];
    // VIIPER 的结构化反馈在报告未设置灯色时也返回零。
    FeedbackTarget::update(
        device,
        Feedback {
            motors: [large, small],
            color: (color != [0; 3]).then_some(color),
        },
    );
}
