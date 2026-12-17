//! Windows 虚拟 USB 设备就绪确认、XInput 槽位与 USB/IP 重连清理。

use std::io;
use std::path::PathBuf;
use std::process::Command;
use std::process::Stdio;
use std::time::Duration;

use fs_kit::wait::wait_for;
use libloading::os::windows::Library;
use padnorm_gamepad::OutputError;
use padnorm_gamepad::models::OutputKind;
use padnorm_gamepad::models::UsbOutput;
use windows_sys::Win32::Foundation::ERROR_DEVICE_NOT_CONNECTED;

use crate::discovery;
use crate::process::background;

// LOAD_LIBRARY_SEARCH_SYSTEM32，限制到系统目录加载 XInput。
const SEARCH_SYSTEM32: u32 = 0x0000_0800;
type Capabilities = unsafe extern "system" fn(u32, u32, *mut [u32; 5]) -> u32;

struct XInputSlot {
    _library: Library,
    capabilities: Capabilities,
    index: u32,
}

impl XInputSlot {
    fn available() -> io::Result<Option<Self>> {
        let library = unsafe { Library::load_with_flags("xinput1_4.dll", SEARCH_SYSTEM32) }
            .map_err(io::Error::other)?;
        let capabilities: Capabilities = unsafe {
            *library
                .get(b"XInputGetCapabilities\0")
                .map_err(io::Error::other)?
        };
        Ok((0..4)
            .find(|&index| Self::status(capabilities, index) == ERROR_DEVICE_NOT_CONNECTED)
            .map(|index| Self {
                _library: library,
                capabilities,
                index,
            }))
    }

    fn ready(&self, path: &str) -> bool {
        Self::status(self.capabilities, self.index) == 0
            && discovery::xusb_slot(path) == Some(self.index as u8)
    }

    fn status(capabilities: Capabilities, index: u32) -> u32 {
        // 缓冲区满足 XINPUT_CAPABILITIES 的大小与对齐要求。
        unsafe { capabilities(index, 0, &mut [0; 5]) }
    }
}

/// 各类输出都要等新虚拟接口出现，Xbox 还要确认该接口占用了预期槽位。
pub fn attach<T>(
    kind: UsbOutput,
    cancelled: impl Fn() -> bool,
    open: impl FnOnce(bool) -> io::Result<(T, u16, u32)>,
) -> io::Result<T> {
    if cancelled() {
        return Err(io::ErrorKind::Interrupted.into());
    }
    let slot = if kind == UsbOutput::Gamepad(OutputKind::Xbox360) {
        Some(
            XInputSlot::available()?
                .ok_or_else(|| io::Error::other(OutputError::CapacityExhausted))?,
        )
    } else {
        None
    };
    let (output, port, bus) = open(true)?;
    // 超时或枚举失败时直接释放本次挂接的端点，由会话执行原有回退。
    if discovery::wait_for_output(kind, port, bus, cancelled, |path| {
        slot.as_ref().is_none_or(|slot| slot.ready(path))
    })? {
        Ok(output)
    } else {
        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            OutputError::ReadyTimeout,
        ))
    }
}

pub fn cancel_reconnect(port: u16, bus: u32) -> io::Result<()> {
    // 只取消此服务的 USB/IP 总线位置，保留其他设备的重连。
    let Some(directory) =
        std::env::var_os("ProgramW6432").or_else(|| std::env::var_os("ProgramFiles"))
    else {
        return Ok(());
    };
    let executable = PathBuf::from(directory).join("USBip/usbip.exe");
    let mut child = background(&mut Command::new(executable))
        .args([
            "--tcp-port",
            &port.to_string(),
            "attach",
            "--remote",
            "localhost",
            "--bus-id",
            &format!("{bus}-1"),
            "--stop",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let error = match wait_for(Duration::from_secs(2), Duration::from_millis(10), || {
        child.try_wait()
    }) {
        Ok(Some(status)) if status.success() => return Ok(()),
        Ok(Some(status)) => return Err(io::Error::other(status.to_string())),
        Ok(None) => io::ErrorKind::TimedOut.into(),
        Err(error) => error,
    };
    let _ = child.kill();
    let _ = child.wait();
    Err(error)
}
