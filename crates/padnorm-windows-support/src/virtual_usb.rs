//! Windows 虚拟 USB 运行库路径、XInput 槽位与 USB/IP 重连清理。

use std::fmt;
use std::io;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::process::Stdio;
use std::time::Duration;

use libloading::os::windows::Library;
use padnorm_wait::wait_for;
use windows_sys::Win32::Foundation::ERROR_DEVICE_NOT_CONNECTED;
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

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

    fn ready(&self) -> bool {
        Self::status(self.capabilities, self.index) == 0
    }

    fn status(capabilities: Capabilities, index: u32) -> u32 {
        // 缓冲区满足 XINPUT_CAPABILITIES 的大小与对齐要求。
        unsafe { capabilities(index, 0, &mut [0; 5]) }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OutputError {
    CapacityExhausted,
    ReadyTimeout,
}

impl fmt::Display for OutputError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::CapacityExhausted => "没有可用的虚拟手柄输出容量",
            Self::ReadyTimeout => "等待虚拟手柄输出就绪超时",
        })
    }
}

impl std::error::Error for OutputError {}

/// 挂接 Xbox 虚拟输出并等待系统识别后返回端点。
pub fn attach_xbox<T>(attach: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    let slot =
        XInputSlot::available()?.ok_or_else(|| io::Error::other(OutputError::CapacityExhausted))?;
    let output = attach()?;
    // 会话恢复实体前，等待虚拟输出占用挂接前探测到的槽位。
    wait_for(Duration::from_secs(10), Duration::from_millis(20), || {
        Ok(slot.ready().then_some(()))
    })?
    .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, OutputError::ReadyTimeout))?;
    Ok(output)
}

pub fn viiper_library() -> io::Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name("libVIIPER_raw.dll"))
}

pub fn cancel_reconnect(port: u16, bus: u32) -> io::Result<()> {
    // 只取消此服务的 USB/IP 总线位置，保留其他设备的重连。
    let Some(directory) =
        std::env::var_os("ProgramW6432").or_else(|| std::env::var_os("ProgramFiles"))
    else {
        return Ok(());
    };
    let mut child = Command::new(PathBuf::from(directory).join("USBip/usbip.exe"))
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
        .creation_flags(CREATE_NO_WINDOW)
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
