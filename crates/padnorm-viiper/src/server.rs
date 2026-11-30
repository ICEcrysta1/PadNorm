//! 共享的 VIIPER USB/IP 服务创建、挂接和清理。

use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

use crate::Error;

#[derive(Clone, Copy, Default)]
pub struct Feedback {
    pub motors: [u8; 2],
    pub color: Option<[u8; 3]>,
}

// VIIPER 的反馈回调只携带设备句柄。调用方读取最近一次反馈。
static FEEDBACK: Mutex<BTreeMap<usize, Arc<AtomicU64>>> = Mutex::new(BTreeMap::new());

pub(super) struct FeedbackTarget {
    device: usize,
    state: Arc<AtomicU64>,
}

impl FeedbackTarget {
    pub(super) fn new(device: usize) -> std::io::Result<Self> {
        let state = Arc::new(AtomicU64::new(0));
        FEEDBACK
            .lock()
            .map_err(|_| std::io::Error::other(Error::FeedbackLock))?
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

impl Drop for FeedbackTarget {
    fn drop(&mut self) {
        if let Ok(mut targets) = FEEDBACK.lock() {
            targets.remove(&self.device);
        }
    }
}

pub struct UsbIpServer {
    // Go 运行时会创建线程。会话结束后动态库需要保持加载。
    pub(super) library: std::mem::ManuallyDrop<libloading::Library>,
    pub(super) handle: usize,
    pub(super) bus: u32,
    port: u16,
    cancel_reconnect: Option<fn(u16, u32)>,
    create_bus: unsafe extern "C" fn(usize, *mut u32) -> u8,
    remove_bus: unsafe extern "C" fn(usize, u32) -> u8,
    close_server: unsafe extern "C" fn(usize) -> u8,
}

impl UsbIpServer {
    /// 启动 USB/IP 监听服务，供仅需服务端口的调用方使用。
    ///
    /// # Safety
    ///
    /// 路径须指向采用本包所绑定 ABI 的可信 VIIPER 库。
    pub unsafe fn listen(path: &Path, port: u16) -> io::Result<Self> {
        let mut server = unsafe { Self::load(path, None)? };
        server.bind(port)?;
        Ok(server)
    }

    pub fn local_port(&self) -> u16 {
        self.port
    }

    pub(super) unsafe fn load(
        path: &Path,
        cancel_reconnect: Option<fn(u16, u32)>,
    ) -> io::Result<Self> {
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
            cancel_reconnect,
        })
    }

    pub(super) fn start(&mut self, port: u16) -> std::io::Result<()> {
        self.bind(port)?;
        if unsafe { (self.create_bus)(self.handle, &mut self.bus) } == 0 {
            return Err(std::io::Error::other(Error::BusCreate));
        }
        Ok(())
    }

    fn bind(&mut self, port: u16) -> std::io::Result<()> {
        use std::ffi::CString;
        use std::ffi::c_char;

        if port != 0 && port < 1024 {
            return Err(io::Error::other(Error::UsbIpPort));
        }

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
            return Err(io::Error::other(Error::UsbIpStart(
                address.to_string_lossy().into_owned(),
            )));
        }
        // 端口0由原生服务原子绑定；挂接和退出清理使用同一个实际端口。
        self.port = unsafe { get_port(self.handle) };
        Ok(())
    }
}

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
        if self.bus != 0
            && let Some(cancel_reconnect) = self.cancel_reconnect
        {
            cancel_reconnect(self.port, self.bus);
        }
    }
}
