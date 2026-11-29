//! VIIPER 的 DualSense 与 Edge 状态接口及反馈回调。

use std::ffi::c_void;
use std::io;
use std::path::Path;
use std::ptr::null_mut;

use super::DeviceState;
use crate::mapping::gamepad::DeviceError;
use crate::mapping::gamepad::device::models::DeviceKind;
use crate::mapping::gamepad::outputs::viiper::Feedback;
use crate::mapping::gamepad::outputs::viiper::FeedbackTarget;
use crate::mapping::gamepad::outputs::viiper::UsbIpServer;

type Create = unsafe extern "C" fn(usize, *mut usize, u32, u8, u16, u16, *mut c_void) -> u8;
type Submit = unsafe extern "C" fn(usize, DeviceState) -> u8;
type RemoveDevice = unsafe extern "C" fn(usize) -> u8;
type OutputCallback = unsafe extern "C" fn(usize, u8, u8, u8, u8, u8, u8);
type SetOutput = unsafe extern "C" fn(usize, Option<OutputCallback>) -> u8;

pub(crate) struct NativeDevice {
    server: UsbIpServer,
    device: usize,
    submit: Submit,
    remove_device: RemoveDevice,
    feedback: Option<FeedbackTarget>,
}

impl NativeDevice {
    pub fn open(path: &Path, kind: DeviceKind) -> io::Result<Self> {
        let symbol: &[u8] = match kind {
            DeviceKind::DualSense5 => b"CreateDualSenseDevice\0",
            DeviceKind::DualSenseEdge => b"CreateDualSenseEdgeDevice\0",
            DeviceKind::Xbox360 => unreachable!("Xbox 使用独立的 VIIPER 状态接口"),
        };
        let server = UsbIpServer::load(path)?;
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
            return Err(io::Error::other(DeviceError::DualSenseAttach));
        }
        device.feedback = Some(FeedbackTarget::new(device.device)?);
        if unsafe { set_output(device.device, Some(feedback)) } == 0 {
            return Err(io::Error::other(DeviceError::DualSenseFeedback));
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
            return Err(io::Error::other(DeviceError::DualSenseSubmit));
        }
        Ok(())
    }
}

impl Drop for NativeDevice {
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
