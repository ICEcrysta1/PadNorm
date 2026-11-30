//! 共享的 VIIPER USB/IP 服务创建、挂接和清理。

#[cfg(windows)]
use std::collections::BTreeMap;
#[cfg(windows)]
use std::sync::Arc;
#[cfg(windows)]
use std::sync::Mutex;
#[cfg(windows)]
use std::sync::atomic::AtomicU64;
#[cfg(windows)]
use std::sync::atomic::Ordering;

use crate::i18n::message;
#[cfg(windows)]
use crate::mapping::gamepad::DeviceError;

#[cfg(windows)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Feedback {
    pub motors: [u8; 2],
    pub color: Option<[u8; 3]>,
}

// VIIPER 的反馈回调只携带设备句柄。设备线程读取最新状态并调用 SDL。
#[cfg(windows)]
static FEEDBACK: Mutex<BTreeMap<usize, Arc<AtomicU64>>> = Mutex::new(BTreeMap::new());

#[cfg(windows)]
pub(super) struct FeedbackTarget {
    device: usize,
    state: Arc<AtomicU64>,
}

#[cfg(windows)]
impl FeedbackTarget {
    pub(super) fn new(device: usize) -> std::io::Result<Self> {
        let state = Arc::new(AtomicU64::new(0));
        FEEDBACK
            .lock()
            .map_err(|_| std::io::Error::other(DeviceError::FeedbackLock))?
            .insert(device, state.clone());
        Ok(Self { device, state })
    }

    pub(super) fn latest(&self) -> Feedback {
        let [left, right, red, green, blue, has_color, _, _] =
            self.state.load(Ordering::Relaxed).to_le_bytes();
        Feedback {
            motors: [left, right],
            color: (has_color != 0).then_some([red, green, blue]),
        }
    }

    pub(super) fn update(device: usize, value: Feedback) {
        if let Ok(targets) = FEEDBACK.lock()
            && let Some(state) = targets.get(&device)
        {
            let [left, right] = value.motors;
            let [red, green, blue] = value.color.unwrap_or_default();
            state.store(
                u64::from_le_bytes([
                    left,
                    right,
                    red,
                    green,
                    blue,
                    u8::from(value.color.is_some()),
                    0,
                    0,
                ]),
                Ordering::Relaxed,
            );
        }
    }
}

#[cfg(windows)]
impl Drop for FeedbackTarget {
    fn drop(&mut self) {
        if let Ok(mut targets) = FEEDBACK.lock() {
            targets.remove(&self.device);
        }
    }
}

#[cfg(windows)]
pub(crate) struct UsbIpServer {
    // Go runtime 会创建线程，不按普通 DLL 卸载；所有协议共用同一资源归属。
    pub(super) library: std::mem::ManuallyDrop<libloading::Library>,
    pub(super) handle: usize,
    pub(super) bus: u32,
    port: u16,
    create_bus: unsafe extern "C" fn(usize, *mut u32) -> u8,
    remove_bus: unsafe extern "C" fn(usize, u32) -> u8,
    close_server: unsafe extern "C" fn(usize) -> u8,
}

#[cfg(windows)]
impl UsbIpServer {
    pub(super) fn load(path: &std::path::Path) -> std::io::Result<Self> {
        use std::io;
        use std::mem::ManuallyDrop;
        let library = ManuallyDrop::new(
            unsafe { libloading::Library::new(path.canonicalize()?) }.map_err(io::Error::other)?,
        );
        Ok(Self {
            create_bus: unsafe { *library.get(b"CreateUSBBus\0").map_err(io::Error::other)? },
            remove_bus: unsafe { *library.get(b"RemoveUSBBus\0").map_err(io::Error::other)? },
            close_server: unsafe { *library.get(b"CloseUSBServer\0").map_err(io::Error::other)? },
            library,
            handle: 0,
            bus: 0,
            port: 0,
        })
    }

    pub(super) fn start(&mut self, port: u16) -> std::io::Result<()> {
        if port != 0 && port < 1024 {
            return Err(std::io::Error::other(DeviceError::UsbIpPort));
        }
        self.bind(port)?;
        if unsafe { (self.create_bus)(self.handle, &mut self.bus) } == 0 {
            return Err(std::io::Error::other(DeviceError::BusCreate));
        }
        Ok(())
    }

    fn bind(&mut self, port: u16) -> std::io::Result<()> {
        use std::ffi::CString;
        use std::ffi::c_char;
        use std::io;

        #[repr(C)]
        struct ServerConfig {
            address: *mut c_char,
            connection_timeout_ms: u64,
            device_handler_connect_timeout_ms: u64,
            write_batch_flush_interval_ms: u32,
        }
        type NewServer = unsafe extern "C" fn(
            *mut ServerConfig,
            *mut usize,
            Option<unsafe extern "C" fn(i32, *const c_char)>,
        ) -> u8;
        let new_server: NewServer = unsafe {
            *self
                .library
                .get(b"NewUSBServer\0")
                .map_err(io::Error::other)?
        };
        let get_port: unsafe extern "C" fn(usize) -> u16 = unsafe {
            *self
                .library
                .get(b"GetUSBServerPort\0")
                .map_err(io::Error::other)?
        };
        let address = CString::new(format!("127.0.0.1:{port}")).map_err(io::Error::other)?;
        let mut config = ServerConfig {
            address: address.as_ptr().cast_mut(),
            connection_timeout_ms: 30000,
            device_handler_connect_timeout_ms: 5000,
            write_batch_flush_interval_ms: 0,
        };
        if unsafe { new_server(&mut config, &mut self.handle, None) } == 0 {
            return Err(io::Error::other(DeviceError::UsbIpStart(
                address.to_string_lossy().into_owned(),
            )));
        }
        // 端口0由原生服务原子绑定；挂接和退出清理使用同一个实际端口。
        self.port = unsafe { get_port(self.handle) };
        Ok(())
    }
}

#[cfg(windows)]
impl Drop for UsbIpServer {
    fn drop(&mut self) {
        if self.bus != 0 {
            unsafe {
                (self.remove_bus)(self.handle, self.bus);
            }
        }
        if self.handle != 0 {
            unsafe {
                (self.close_server)(self.handle);
            }
        }
        if self.bus != 0 {
            stop_usbip_reconnect(self.port, self.bus);
        }
    }
}

#[cfg(windows)]
fn stop_usbip_reconnect(port: u16, bus: u32) {
    // USBip 会重连已删除的设备；只取消本服务的单设备位置，避免下次启动重复挂接。
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    use std::process::Stdio;
    use std::time::Duration;
    let program_files =
        std::env::var_os("ProgramW6432").or_else(|| std::env::var_os("ProgramFiles"));
    if let Some(program_files) = program_files {
        let mut child =
            Command::new(std::path::PathBuf::from(program_files).join("USBip/usbip.exe"))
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
                .creation_flags(0x08000000)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
        match &mut child {
            Ok(child) => match crate::wait::wait_for(
                Duration::from_secs(2),
                Duration::from_millis(10),
                || child.try_wait(),
            ) {
                Ok(Some(status)) if !status.success() => {
                    crate::messages::diagnostic(message::err_device_usbip_cancel(&status));
                }
                Ok(Some(_)) => {}
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    crate::messages::diagnostic(message::err_device_usbip_cancel_timeout());
                }
            },
            Err(error) => crate::messages::diagnostic(message::err_device_usbip_cleanup(&error)),
        }
    }
}

#[cfg(test)]
#[path = "../../../../tests/src/mapping/gamepad/outputs/viiper_test.rs"]
mod tests;
