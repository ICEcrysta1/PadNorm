//! 共享的 VIIPER USB/IP 服务创建、挂接和清理。

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicU32;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

use libloading::Library;

use crate::Error;

// VIIPER 的总线注册表由进程内各服务共享，总线编号须在进程内唯一。
static NEXT_BUS: AtomicU32 = AtomicU32::new(1);

// Go 运行时会创建线程，每个 DLL 只加载一次并保留到进程退出。
static LIBRARIES: Mutex<BTreeMap<PathBuf, Arc<Library>>> = Mutex::new(BTreeMap::new());

/// 返回构建部署在主程序同级的 VIIPER 运行库路径。
pub fn bundled_library() -> io::Result<PathBuf> {
    let name = option_env!("PADNORM_VIIPER_LIBRARY_NAME").ok_or(io::ErrorKind::Unsupported)?;
    Ok(std::env::current_exe()?.with_file_name(name))
}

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
        Self::read(&self.state)
    }

    fn read(state: &AtomicU64) -> Feedback {
        let [left, right, red, green, blue, has_color, _, _] =
            state.load(Ordering::Relaxed).to_le_bytes();
        Feedback {
            motors: [left, right],
            color: (has_color != 0).then_some([red, green, blue]),
        }
    }

    pub(super) fn update(device: usize, update: impl FnOnce(&mut Feedback)) {
        if let Ok(targets) = FEEDBACK.lock()
            && let Some(state) = targets.get(&device)
        {
            let mut value = Self::read(state);
            update(&mut value);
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

pub(super) struct UsbIpServer {
    library: Arc<Library>,
    pub(super) handle: usize,
    pub(super) bus: u32,
    port: u16,
    cancel_reconnect: Option<Box<dyn Fn(u16, u32) + Send + Sync>>,
    create_bus: unsafe extern "C" fn(usize, *mut u32) -> u8,
    remove_bus: unsafe extern "C" fn(usize, u32) -> u8,
    close_server: unsafe extern "C" fn(usize) -> u8,
}

impl UsbIpServer {
    pub(super) unsafe fn load(
        path: &Path,
        cancel_reconnect: Option<Box<dyn Fn(u16, u32) + Send + Sync>>,
    ) -> io::Result<Self> {
        let path = path.canonicalize()?;
        let library = {
            let mut libraries = LIBRARIES
                .lock()
                .map_err(|_| io::Error::other("VIIPER 动态库缓存锁已中毒"))?;
            match libraries.entry(path) {
                Entry::Occupied(entry) => Arc::clone(entry.get()),
                Entry::Vacant(entry) => {
                    let library = unsafe { Library::new(entry.key()) }.map_err(io::Error::other)?;
                    Arc::clone(entry.insert(Arc::new(library)))
                }
            }
        };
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

    /// # Safety
    /// T 必须与运行库中该名称对应的函数签名完全一致。
    pub(super) unsafe fn symbol<T: Copy>(&self, name: &[u8]) -> io::Result<T> {
        unsafe {
            self.library
                .get(name)
                .map(|symbol| *symbol)
                .map_err(io::Error::other)
        }
    }

    pub(super) fn start(&mut self, port: u16) -> std::io::Result<()> {
        self.bind(port)?;
        let mut bus = NEXT_BUS.fetch_add(1, Ordering::Relaxed);
        if unsafe { (self.create_bus)(self.handle, &mut bus) } == 0 {
            return Err(std::io::Error::other(Error::BusCreate));
        }
        self.bus = bus;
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
        let new_server: NewServer = unsafe { self.symbol(b"NewUSBServer\0")? };
        let get_port: unsafe extern "C" fn(usize) -> u16 =
            unsafe { self.symbol(b"GetUSBServerPort\0")? };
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
            && let Some(cancel_reconnect) = &self.cancel_reconnect
        {
            cancel_reconnect(self.port, self.bus);
        }
    }
}

#[cfg(feature = "test-support")]
#[path = "../tests/src/server_test.rs"]
pub mod test_support;
