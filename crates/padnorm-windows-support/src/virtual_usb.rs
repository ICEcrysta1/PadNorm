//! Windows 虚拟 USB 运行库路径、XInput 槽位与 USB/IP 重连清理。

use std::io;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Child;
use std::process::Command;
use std::process::Stdio;

use libloading::os::windows::Library;
use windows_sys::Win32::Foundation::ERROR_DEVICE_NOT_CONNECTED;
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

// LOAD_LIBRARY_SEARCH_SYSTEM32，限制到系统目录加载 XInput。
const SEARCH_SYSTEM32: u32 = 0x0000_0800;
type Capabilities = unsafe extern "system" fn(u32, u32, *mut [u32; 5]) -> u32;

pub struct XboxSlot {
    _library: Library,
    capabilities: Capabilities,
    index: u32,
}

impl XboxSlot {
    pub fn available() -> io::Result<Option<Self>> {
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

    pub fn ready(&self) -> bool {
        Self::status(self.capabilities, self.index) == 0
    }

    fn status(capabilities: Capabilities, index: u32) -> u32 {
        // 缓冲区满足 XINPUT_CAPABILITIES 的大小与对齐要求。
        unsafe { capabilities(index, 0, &mut [0; 5]) }
    }
}

pub fn viiper_library() -> io::Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name("libVIIPER_raw.dll"))
}

pub fn cancel_reconnect(port: u16, bus: u32) -> io::Result<Option<Child>> {
    // 只取消此服务的 USB/IP 总线位置，保留其他设备的重连。
    std::env::var_os("ProgramW6432")
        .or_else(|| std::env::var_os("ProgramFiles"))
        .map(|directory| {
            Command::new(PathBuf::from(directory).join("USBip/usbip.exe"))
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
                .spawn()
        })
        .transpose()
}
