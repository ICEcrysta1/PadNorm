//! 将统一映射帧提交到 VIIPER 虚拟手柄，管理设备生命周期和反馈。

use std::ffi::c_void;
use std::io;
use std::path::Path;
use std::ptr::null_mut;

use padnorm_gamepad::GamepadButton;
use padnorm_gamepad::GamepadOutput;
use padnorm_gamepad::models::OutputKind;

mod dualsense;
mod error;
mod quantization;
mod server;
mod switch;
mod xbox;

pub use error::Error;
pub use server::Feedback;
use server::FeedbackTarget;
use server::UsbIpServer;
pub use server::bundled_library;

type CreateHid = unsafe extern "C" fn(usize, *mut usize, u32, u8, u16, u16, *mut c_void) -> u8;
type CreateXbox = unsafe extern "C" fn(usize, *mut usize, u32, u8, u16, u16, u8) -> u8;
type Remove = unsafe extern "C" fn(usize) -> u8;
type Submit<T> = unsafe extern "C" fn(usize, T) -> u8;
type Listen<T> = unsafe extern "C" fn(usize, T) -> u8;

// 函数指针与 C 报告布局一一对应，加载后每帧直接调用。
enum Protocol {
    DualSense(Submit<dualsense::DeviceState>),
    DualShock4(Submit<dualsense::Ds4State>),
    Xbox360(Submit<xbox::OutputReport>),
    Switch2Pro(Submit<switch::DeviceState>),
}

fn encode_buttons(
    controls: &[GamepadButton],
    output: &GamepadOutput,
    mask: impl Fn(GamepadButton) -> u32,
) -> u32 {
    controls
        .iter()
        .copied()
        .filter(|&button| output.button(button).pressed)
        .fold(0, |bits, button| bits | mask(button))
}

pub struct Endpoint {
    server: UsbIpServer,
    device: usize,
    kind: OutputKind,
    protocol: Protocol,
    remove: Remove,
    feedback: Option<FeedbackTarget>,
}

impl Endpoint {
    /// 注册反馈并提交中立帧后再挂接虚拟设备。
    ///
    /// # Safety
    /// 路径须指向采用本包所绑定 ABI 的可信 VIIPER 库。
    pub unsafe fn open(
        path: &Path,
        kind: OutputKind,
        cancel_reconnect: impl Fn(u16, u32) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let server = unsafe { UsbIpServer::load(path, Some(Box::new(cancel_reconnect)))? };
        Self::attach(server, kind, true)
    }

    fn attach(mut server: UsbIpServer, kind: OutputKind, local: bool) -> io::Result<Self> {
        use OutputKind::*;
        server.start()?;
        let mut device = 0;
        let (vendor, product) = kind.usb_id();
        // 禁用创建时的自动挂接，避免主机在反馈回调就绪前发出首个输出报告。
        let (protocol, remove, created) = unsafe {
            let create_hid = |name: &[u8], device: &mut usize| -> io::Result<u8> {
                let create: CreateHid = server.symbol(name)?;
                Ok(create(
                    server.handle,
                    device,
                    server.bus,
                    0,
                    vendor,
                    product,
                    null_mut(),
                ))
            };
            match kind {
                DualSense | DualSenseEdge => (
                    Protocol::DualSense(server.symbol(b"SetDualSenseDeviceState\0")?),
                    server.symbol(b"RemoveDualSense\0")?,
                    create_hid(
                        if kind == DualSense {
                            b"CreateDualSense\0"
                        } else {
                            b"CreateDualSenseEdge\0"
                        },
                        &mut device,
                    )?,
                ),
                DualShock4 => (
                    Protocol::DualShock4(server.symbol(b"SetDS4DeviceState\0")?),
                    server.symbol(b"RemoveDS4\0")?,
                    create_hid(b"CreateDS4\0", &mut device)?,
                ),
                Switch2Pro => (
                    Protocol::Switch2Pro(server.symbol(b"SetNS2ProDeviceState\0")?),
                    server.symbol(b"RemoveNS2Pro\0")?,
                    create_hid(b"CreateNS2Pro\0", &mut device)?,
                ),
                Xbox360 => {
                    let create: CreateXbox = server.symbol(b"CreateXbox360\0")?;
                    (
                        Protocol::Xbox360(server.symbol(b"SetXbox360DeviceState\0")?),
                        server.symbol(b"RemoveXbox360\0")?,
                        create(
                            server.handle,
                            &mut device,
                            server.bus,
                            0,
                            vendor,
                            product,
                            1,
                        ),
                    )
                }
            }
        };
        if created == 0 {
            return Err(io::Error::other(Error::Attach(kind)));
        }
        // 设备创建后立即交给端点持有，后续任一步失败都按相同次序释放。
        let mut endpoint = Self {
            server,
            device,
            kind,
            protocol,
            remove,
            feedback: None,
        };
        endpoint.feedback = Some(FeedbackTarget::new(device)?);
        let server = &endpoint.server;
        let registered = unsafe {
            match endpoint.protocol {
                Protocol::DualSense(_) => server
                    .symbol::<Listen<dualsense::Callback>>(b"SetDualSenseOutputCallback\0")?(
                    device,
                    dualsense::feedback,
                ),
                Protocol::DualShock4(_) => server
                    .symbol::<Listen<dualsense::Ds4Callback>>(b"SetDS4OutputCallback\0")?(
                    device,
                    dualsense::ds4_feedback,
                ),
                Protocol::Xbox360(_) => server
                    .symbol::<Listen<xbox::Callback>>(b"SetXbox360RumbleCallback\0")?(
                    device,
                    xbox::rumble,
                ),
                Protocol::Switch2Pro(_) => server
                    .symbol::<Listen<switch::Callback>>(b"SetNS2ProOutputCallback\0")?(
                    device,
                    switch::feedback,
                ),
            }
        };
        if registered == 0 {
            return Err(io::Error::other(Error::Feedback(kind)));
        }
        endpoint.submit(&GamepadOutput::default())?;
        // 每个端点独占一个服务，回调与首帧就绪后才接收 USB/IP 请求。
        let publish: unsafe extern "C" fn(usize, u8) -> u8 =
            unsafe { server.symbol(b"PublishUSBDevice\0")? };
        if unsafe { publish(device, u8::from(local)) } == 0 {
            return Err(io::Error::other(Error::Attach(kind)));
        }
        Ok(endpoint)
    }

    pub fn kind(&self) -> OutputKind {
        self.kind
    }

    pub fn feedback(&self) -> Feedback {
        self.feedback
            .as_ref()
            .map_or_else(Feedback::default, FeedbackTarget::latest)
    }

    pub fn submit(&self, output: &GamepadOutput) -> io::Result<()> {
        let submitted = unsafe {
            match self.protocol {
                Protocol::DualSense(send) => send(
                    self.device,
                    dualsense::from_mapped(self.kind.output_buttons(), output),
                ),
                Protocol::DualShock4(send) => {
                    send(self.device, dualsense::Ds4State::from_mapped(output))
                }
                Protocol::Xbox360(send) => {
                    send(self.device, xbox::OutputReport::from_mapped(output))
                }
                Protocol::Switch2Pro(send) => {
                    send(self.device, switch::DeviceState::from_mapped(output))
                }
            }
        };
        if submitted == 0 {
            return Err(io::Error::other(Error::Submit(self.kind)));
        }
        Ok(())
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        self.feedback.take();
        unsafe { (self.remove)(self.device) };
    }
}

#[cfg(test)]
#[path = "../tests/src/lib_test.rs"]
mod tests;
