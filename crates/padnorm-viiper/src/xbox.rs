//! 复用 VIIPER 的 Xbox 360 状态接口，向所选实体转发双电机反馈。

use std::io;
use std::path::Path;

use super::Error;
use super::Feedback;
use super::server::FeedbackTarget;
use super::server::UsbIpServer;

type Create = unsafe extern "C" fn(usize, *mut usize, u32, u8, u16, u16, u8) -> u8;
type Submit = unsafe extern "C" fn(usize, DeviceState) -> u8;
type RemoveDevice = unsafe extern "C" fn(usize) -> u8;
type RumbleCallback = unsafe extern "C" fn(usize, u8, u8);
type SetRumble = unsafe extern "C" fn(usize, Option<RumbleCallback>) -> u8;

/// ABI 布局对应 third_party/viiper/libVIIPER.h 的 Xbox360DeviceState。
#[repr(C)]
struct DeviceState {
    buttons: u32,
    left_trigger: u8,
    right_trigger: u8,
    lx: i16,
    ly: i16,
    rx: i16,
    ry: i16,
    reserved: [u8; 6],
}

pub struct Xbox360 {
    server: UsbIpServer,
    device: usize,
    submit: Submit,
    remove_device: RemoveDevice,
    feedback: Option<FeedbackTarget>,
}

impl Xbox360 {
    /// 挂接虚拟 Xbox 360，注册反馈回调并发送初始中立状态。
    ///
    /// # Safety
    ///
    /// 路径须指向采用本包所绑定 ABI 的可信 VIIPER 库。
    pub unsafe fn open(
        path: &Path,
        port: u16,
        cancel_reconnect: impl Fn(u16, u32) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let server = unsafe { UsbIpServer::load(path, Some(Box::new(cancel_reconnect)))? };
        let library = &server.library;
        let create: Create = unsafe {
            *library
                .get(b"CreateXbox360Device\0")
                .map_err(io::Error::other)?
        };
        let set_rumble: SetRumble = unsafe {
            *library
                .get(b"SetXbox360RumbleCallback\0")
                .map_err(io::Error::other)?
        };
        let mut device = Self {
            submit: unsafe {
                *library
                    .get(b"SetXbox360DeviceState\0")
                    .map_err(io::Error::other)?
            },
            remove_device: unsafe {
                *library
                    .get(b"RemoveXbox360Device\0")
                    .map_err(io::Error::other)?
            },
            server,
            device: 0,
            feedback: None,
        };
        device.server.start(port)?;
        // 输出始终使用虚拟 Xbox 360 的 VID/PID。
        if unsafe {
            create(
                device.server.handle,
                &mut device.device,
                device.server.bus,
                1,
                0x045e,
                0x028e,
                1,
            )
        } == 0
        {
            return Err(io::Error::other(Error::XboxAttach));
        }
        device.feedback = Some(FeedbackTarget::new(device.device)?);
        if unsafe { set_rumble(device.device, Some(rumble)) } == 0 {
            return Err(io::Error::other(Error::XboxFeedback));
        }
        device.submit(0, [0; 2], [[0; 2]; 2])?;
        Ok(device)
    }

    pub fn feedback(&self) -> Feedback {
        self.feedback
            .as_ref()
            .map_or_else(Feedback::default, FeedbackTarget::latest)
    }

    pub fn submit(
        &self,
        buttons: u16,
        [left_trigger, right_trigger]: [u8; 2],
        [[lx, ly], [rx, ry]]: [[i16; 2]; 2],
    ) -> io::Result<()> {
        let state = DeviceState {
            buttons: u32::from(buttons),
            left_trigger,
            right_trigger,
            lx,
            ly,
            rx,
            ry,
            reserved: [0; 6],
        };
        if unsafe { (self.submit)(self.device, state) } == 0 {
            return Err(io::Error::other(Error::XboxSubmit));
        }
        Ok(())
    }
}

impl Drop for Xbox360 {
    fn drop(&mut self) {
        if self.device != 0 {
            self.feedback.take();
            unsafe {
                (self.remove_device)(self.device);
            }
        }
    }
}

unsafe extern "C" fn rumble(handle: usize, left: u8, right: u8) {
    FeedbackTarget::update(
        handle,
        Feedback {
            motors: [left, right],
            color: None,
        },
    );
}
