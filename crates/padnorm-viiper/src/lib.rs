//! 通过统一的 VIIPER 端点发布手柄、键盘和鼠标，提交状态并管理反馈。

use std::ffi::c_void;
use std::io;
use std::path::Path;
use std::ptr::null_mut;

use padnorm_gamepad::GamepadButton;
use padnorm_gamepad::GamepadOutput;
use padnorm_gamepad::models::OutputKind;
pub use padnorm_gamepad::models::UsbOutput;

mod dualsense;
mod error;
mod nintendo_switch_pro;
mod quantization;
mod server;
mod xbox;

pub use error::Error;
pub use server::Feedback;
use server::FeedbackTarget;
use server::UsbIpServer;
pub use server::bundled_library;

/// 键位按 USB HID Usage ID 索引，修饰键占用独立字节。
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct KeyboardState {
    modifiers: u8,
    bitmap: [u8; 32],
}

impl KeyboardState {
    pub fn press(&mut self, usage: u8) {
        if (0xe0..=0xe7).contains(&usage) {
            self.modifiers |= 1 << (usage - 0xe0);
        } else {
            self.bitmap[usize::from(usage / 8)] |= 1 << (usage % 8);
        }
    }
}

/// 按钮保持到下一帧，相对量仅消费一次。字段按 VIIPER C ABI 对齐。
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct MouseState {
    pub buttons: u8,
    pub dx: i16,
    pub dy: i16,
    pub wheel: i16,
    pub pan: i16,
}

pub enum Frame<'a> {
    Gamepad(&'a GamepadOutput),
    Keyboard(KeyboardState),
    Mouse(MouseState),
}

type CreateInput = unsafe extern "C" fn(usize, *mut usize, u32, u8, u16, u16) -> u8;
type CreateHid = unsafe extern "C" fn(usize, *mut usize, u32, u8, u16, u16, *mut c_void) -> u8;
type CreateXbox = unsafe extern "C" fn(usize, *mut usize, u32, u8, u16, u16, u8) -> u8;
type Remove = unsafe extern "C" fn(usize) -> u8;
type Submit<T> = unsafe extern "C" fn(usize, T) -> u8;
type Listen<T> = unsafe extern "C" fn(usize, T) -> u8;

// 函数指针与 C 报告布局一一对应，加载后每帧直接调用。
enum Protocol {
    DualSense(
        Submit<dualsense::DeviceState>,
        dualsense::Encoder,
        &'static [GamepadButton],
    ),
    DualShock4(Submit<dualsense::Ds4State>, dualsense::Encoder),
    Xbox360(Submit<xbox::OutputReport>),
    NintendoSwitch2Pro(Submit<nintendo_switch_pro::DeviceState>),
    Keyboard(Submit<KeyboardState>),
    Mouse(Submit<MouseState>),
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
    kind: UsbOutput,
    protocol: Protocol,
    remove: Remove,
    feedback: Option<FeedbackTarget>,
}

impl Endpoint {
    /// 按需注册手柄反馈并提交中立帧，发布后返回端点、实际监听端口和 USB/IP 总线号。
    ///
    /// # Safety
    /// 路径须指向采用本包所绑定 ABI 的可信 VIIPER 库。
    pub unsafe fn open(
        path: &Path,
        kind: UsbOutput,
        attach_local: bool,
        cancel_reconnect: impl Fn(u16, u32) + Send + Sync + 'static,
    ) -> io::Result<(Self, u16, u32)> {
        let server = unsafe { UsbIpServer::load(path, Some(Box::new(cancel_reconnect)))? };
        Self::attach(server, kind, attach_local)
    }

    /// 仅供测试使用，发布同一构建的回环服务，不挂接系统驱动。
    #[cfg(all(
        any(test, feature = "test-support"),
        target_arch = "x86_64",
        any(windows, target_os = "linux")
    ))]
    pub fn loopback(kind: UsbOutput) -> io::Result<(Self, u16, u32)> {
        let path = Path::new(env!("PADNORM_BUILT_VIIPER_LIBRARY"));
        let server = unsafe { UsbIpServer::load(path, None)? };
        Self::attach(server, kind, false)
    }

    fn attach(
        mut server: UsbIpServer,
        kind: UsbOutput,
        local: bool,
    ) -> io::Result<(Self, u16, u32)> {
        use OutputKind::*;
        use UsbOutput::*;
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
                Keyboard | Mouse => {
                    let (create, submit, remove): (CreateInput, Protocol, Remove) =
                        if kind == Keyboard {
                            (
                                server.symbol(b"CreateKeyboard\0")?,
                                Protocol::Keyboard(server.symbol(b"SetKeyboardDeviceState\0")?),
                                server.symbol(b"RemoveKeyboard\0")?,
                            )
                        } else {
                            (
                                server.symbol(b"CreateMouse\0")?,
                                Protocol::Mouse(server.symbol(b"SetMouseDeviceState\0")?),
                                server.symbol(b"RemoveMouse\0")?,
                            )
                        };
                    (
                        submit,
                        remove,
                        create(server.handle, &mut device, server.bus, 0, vendor, product),
                    )
                }
                Gamepad(model @ (DualSense | DualSenseEdge)) => (
                    Protocol::DualSense(
                        server.symbol(b"SetDualSenseDeviceState\0")?,
                        dualsense::Encoder::default(),
                        model.output_buttons(),
                    ),
                    server.symbol(b"RemoveDualSense\0")?,
                    create_hid(
                        if kind == Gamepad(DualSense) {
                            b"CreateDualSense\0"
                        } else {
                            b"CreateDualSenseEdge\0"
                        },
                        &mut device,
                    )?,
                ),
                Gamepad(DualShock4) => (
                    Protocol::DualShock4(
                        server.symbol(b"SetDS4DeviceState\0")?,
                        dualsense::Encoder::default(),
                    ),
                    server.symbol(b"RemoveDS4\0")?,
                    create_hid(b"CreateDS4\0", &mut device)?,
                ),
                Gamepad(NintendoSwitch2Pro) => (
                    Protocol::NintendoSwitch2Pro(server.symbol(b"SetNS2ProDeviceState\0")?),
                    server.symbol(b"RemoveNS2Pro\0")?,
                    create_hid(b"CreateNS2Pro\0", &mut device)?,
                ),
                Gamepad(Xbox360) => {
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
        endpoint.register_feedback()?;
        // 发布前尚无主机轮询，首帧只入队。销毁前才等待中立报告写回。
        match kind {
            Keyboard => endpoint.submit(Frame::Keyboard(KeyboardState::default()))?,
            Mouse => endpoint.submit(Frame::Mouse(MouseState::default()))?,
            Gamepad(_) => endpoint.submit(Frame::Gamepad(&GamepadOutput::default()))?,
        };
        // 每个端点独占一个服务，回调与首帧就绪后才接收 USB/IP 请求。
        let server = &endpoint.server;
        let publish: unsafe extern "C" fn(usize, u8) -> u8 =
            unsafe { server.symbol(b"PublishUSBDevice\0")? };
        if unsafe { publish(device, u8::from(local)) } == 0 {
            return Err(io::Error::other(Error::Attach(kind)));
        }
        let (port, bus) = (server.port, server.bus);
        Ok((endpoint, port, bus))
    }

    fn register_feedback(&mut self) -> io::Result<()> {
        let device = self.device;
        let server = &self.server;
        let registered = unsafe {
            match self.protocol {
                Protocol::Keyboard(_) | Protocol::Mouse(_) => return Ok(()),
                Protocol::DualSense(..) => server
                    .symbol::<Listen<dualsense::Callback>>(b"SetDualSenseOutputCallback\0")?(
                    device,
                    dualsense::feedback,
                ),
                Protocol::DualShock4(..) => server
                    .symbol::<Listen<dualsense::Ds4Callback>>(b"SetDS4OutputCallback\0")?(
                    device,
                    dualsense::ds4_feedback,
                ),
                Protocol::Xbox360(_) => server
                    .symbol::<Listen<xbox::Callback>>(b"SetXbox360RumbleCallback\0")?(
                    device,
                    xbox::rumble,
                ),
                Protocol::NintendoSwitch2Pro(_) => {
                    server.symbol::<Listen<nintendo_switch_pro::Callback>>(
                        b"SetNS2ProOutputCallback\0",
                    )?(device, nintendo_switch_pro::feedback)
                }
            }
        };
        if registered == 0 {
            return Err(io::Error::other(Error::Feedback(self.kind)));
        }
        self.feedback = Some(FeedbackTarget::new(device)?);
        Ok(())
    }

    pub fn kind(&self) -> UsbOutput {
        self.kind
    }

    pub fn feedback(&self) -> Feedback {
        self.feedback
            .as_ref()
            .map_or_else(Feedback::default, FeedbackTarget::latest)
    }

    /// 返回 false 时，手柄在下一轮提交最新帧，键鼠则需按原顺序重试尚未入队的状态变化。
    pub fn submit(&mut self, frame: Frame<'_>) -> io::Result<bool> {
        let (submitted, complete) = unsafe {
            match (&mut self.protocol, frame) {
                (Protocol::DualSense(send, encoder, controls), Frame::Gamepad(output)) => (
                    send(self.device, encoder.dualsense(controls, output)),
                    !encoder.pending_contacts,
                ),
                (Protocol::DualShock4(send, encoder), Frame::Gamepad(output)) => (
                    send(self.device, encoder.dualshock4(output)),
                    !encoder.pending_contacts,
                ),
                (Protocol::Xbox360(send), Frame::Gamepad(output)) => (
                    send(self.device, xbox::OutputReport::from_mapped(output)),
                    true,
                ),
                (Protocol::NintendoSwitch2Pro(send), Frame::Gamepad(output)) => (
                    send(
                        self.device,
                        nintendo_switch_pro::DeviceState::from_mapped(output),
                    ),
                    true,
                ),
                (Protocol::Keyboard(send), Frame::Keyboard(state)) => {
                    (send(self.device, state), true)
                }
                (Protocol::Mouse(send), Frame::Mouse(state)) => (send(self.device, state), true),
                _ => return Err(io::ErrorKind::InvalidInput.into()),
            }
        };
        match submitted {
            1 => Ok(complete),
            // 键鼠队列暂满，端点和上一帧均有效。
            2 => Ok(false),
            _ => Err(io::Error::other(Error::Submit(self.kind))),
        }
    }

    /// 提交中立帧。键鼠在卸载前还需等待 USB/IP 写完最后一份释放报告。
    pub fn release(&mut self) -> io::Result<()> {
        if matches!(self.kind, UsbOutput::Gamepad(_)) {
            return self
                .submit(Frame::Gamepad(&GamepadOutput::default()))
                .map(drop);
        }
        // 运行库按同一设备句柄提交释放帧，最多等待 500 ms。
        let release: unsafe extern "C" fn(usize) -> u8 =
            unsafe { self.server.symbol(b"ReleaseUSBInput\0")? };
        if unsafe { release(self.device) } == 0 {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                Error::Submit(self.kind),
            ));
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
