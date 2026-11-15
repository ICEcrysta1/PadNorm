//! 按厂商和型号组织的手柄设备模块。

pub mod sony;
pub mod xbox;

#[cfg(windows)]
pub(crate) mod hiding;

/// HID/XUSB 接口路径转换为统一大写的实例 ID；蓝牙内嵌服务 GUID 保留，只剥离末尾接口 GUID。
#[cfg(windows)]
pub(crate) fn interface_instance(path: &str) -> std::io::Result<String> {
    path.strip_prefix(r"\\?\")
        .and_then(|path| path.rsplit_once("#{"))
        .map(|(instance, _)| instance.replace('#', "\\").to_ascii_uppercase())
        .ok_or_else(|| std::io::Error::other(i18n!(err_device_hid_path)))
}

use self::{
    sony::dualsense::InputReport as DualSenseInputReport, xbox::InputReport as XboxInputReport,
};
use crate::mapping::GamepadButton;

#[derive(Debug)]
pub(crate) enum BackendDefinition {
    DualSense(DualSenseUsb),
    Xbox360,
}

/// 报告保持所属协议的原始精度，公共协调层不转换为另一种手柄报告。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum InputReport {
    DualSense(DualSenseInputReport),
    Xbox(XboxInputReport),
}

/// 型号能力与编译内置素材；可编辑的用户映射配置不存放在这里。
#[derive(Debug)]
pub(crate) struct DeviceDefinition {
    pub id: &'static str,
    pub name: &'static str,
    pub vendor_id: u16,
    pub product_id: u16,
    pub buttons: &'static [GamepadButton],
    pub svg: &'static [u8],
    pub layout_yaml: &'static str,
    pub backend: BackendDefinition,
    pub passthrough_supported: bool,
}

impl DeviceDefinition {
    /// 物理控件能力归设备所有；插件注册层只枚举这些抽象身份。
    pub(crate) fn controls(&self) -> impl Iterator<Item = padnorm_plugin_api::Control> + '_ {
        use padnorm_plugin_api::{Control, Stick};
        self.buttons
            .iter()
            .map(|button| button.control())
            .chain([Control::Stick(Stick::Left), Control::Stick(Stick::Right)])
    }

    pub(crate) fn is_xbox(&self) -> bool {
        matches!(self.backend, BackendDefinition::Xbox360)
    }
}

pub(crate) const DEVICES: &[&DeviceDefinition] = &[
    &sony::dualsense_edge::DEFINITION,
    &sony::dualsense_5::DEFINITION,
    &xbox::xbox_360::DEFINITION,
];

pub(crate) fn find(id: &str) -> Option<&'static DeviceDefinition> {
    DEVICES.iter().copied().find(|device| device.id == id)
}

#[cfg(windows)]
use self::{
    sony::dualsense::Passthrough as DualSensePassthrough, xbox::Passthrough as XboxPassthrough,
};
pub(crate) use sony::dualsense::DualSenseUsb;

/// 实体连接方式，与虚拟输出使用的协议分开。
#[cfg(windows)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Transport {
    Usb,
    Bluetooth,
}

/// 已发现的实体实例；运行状态由外围设备线程维护。
#[cfg(windows)]
pub(crate) struct DeviceInstance {
    pub id: String,
    pub model: &'static DeviceDefinition,
    pub transport: Transport,
}

/// 各设备家族自行发现实体，外围无需了解 HID 或 XUSB。
#[cfg(windows)]
pub(crate) fn discover() -> std::io::Result<Vec<DeviceInstance>> {
    let mut devices = sony::dualsense::discover()?;
    devices.extend(xbox::discover()?);
    Ok(devices)
}

#[cfg(windows)]
pub(crate) enum DeviceBackend {
    DualSense(DualSensePassthrough),
    Xbox(XboxPassthrough),
}

#[cfg(windows)]
impl DeviceBackend {
    pub(crate) fn open(model: &'static DeviceDefinition, path: &str) -> std::io::Result<Self> {
        let library = std::env::current_exe()?.with_file_name("libVIIPER_raw.dll");
        // 接管前确认应用配套运行库，不依赖启动目录，也不因缺失文件先重连手柄。
        let library = library.canonicalize().map_err(|error| {
            std::io::Error::new(
                error.kind(),
                i18n!(err_device_library, library.display(), error = error),
            )
        })?;
        match &model.backend {
            BackendDefinition::DualSense(_) => {
                DualSensePassthrough::open_path(&library, 0, model, path).map(Self::DualSense)
            }
            BackendDefinition::Xbox360 => {
                XboxPassthrough::open_path(&library, 0, model, path).map(Self::Xbox)
            }
        }
    }

    pub(crate) fn read(
        &mut self,
        wake: windows_sys::Win32::Foundation::HANDLE,
    ) -> std::io::Result<Option<InputReport>> {
        match self {
            Self::DualSense(device) => device
                .read_with_wake(wake)
                .map(|report| report.map(InputReport::DualSense)),
            Self::Xbox(device) => device.read().map(|report| report.map(InputReport::Xbox)),
        }
    }

    pub(crate) fn submit(&mut self, report: &InputReport) -> std::io::Result<()> {
        match (self, report) {
            (Self::DualSense(device), InputReport::DualSense(report)) => device.submit(report),
            (Self::Xbox(device), InputReport::Xbox(report)) => device.submit(report),
            _ => Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                i18n!(err_device_output_protocol),
            )),
        }
    }

    pub(crate) fn close(self) -> std::io::Result<()> {
        match self {
            Self::DualSense(device) => device.close(),
            Self::Xbox(device) => device.close(),
        }
    }
}

#[cfg(windows)]
pub(crate) struct UsbIpServer {
    // Go runtime 会创建线程，不按普通 DLL 卸载；所有协议共用同一资源归属。
    library: std::mem::ManuallyDrop<libloading::Library>,
    handle: usize,
    bus: u32,
    port: u16,
    create_bus: unsafe extern "C" fn(usize, *mut u32) -> u8,
    remove_bus: unsafe extern "C" fn(usize, u32) -> u8,
    close_server: unsafe extern "C" fn(usize) -> u8,
}

#[cfg(windows)]
impl UsbIpServer {
    fn load(path: &std::path::Path) -> std::io::Result<Self> {
        use std::{io, mem::ManuallyDrop};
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

    fn validate_port(port: u16) -> std::io::Result<()> {
        if port != 0 && port < 1024 {
            return Err(std::io::Error::other(i18n!(err_device_usbip_port)));
        }
        Ok(())
    }

    fn start(&mut self, port: u16) -> std::io::Result<()> {
        self.bind(port)?;
        if unsafe { (self.create_bus)(self.handle, &mut self.bus) } == 0 {
            return Err(std::io::Error::other(i18n!(err_device_bus_create)));
        }
        Ok(())
    }

    fn bind(&mut self, port: u16) -> std::io::Result<()> {
        use std::{
            ffi::{CString, c_char},
            io,
        };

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
            return Err(io::Error::other(i18n!(
                err_device_usbip_start,
                address.to_string_lossy()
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
pub(crate) fn stop_usbip_reconnect(port: u16, bus: u32) {
    // USBip 会重连已删除的设备；只取消本服务的单设备位置，避免下次启动重复挂接。
    use std::{
        os::windows::process::CommandExt,
        process::{Command, Stdio},
        time::{Duration, Instant},
    };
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
                    &format!("{}-1", bus),
                    "--stop",
                ])
                .creation_flags(0x08000000)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
        match &mut child {
            Ok(child) => {
                let deadline = Instant::now() + Duration::from_secs(2);
                loop {
                    match child.try_wait() {
                        Ok(Some(status)) => {
                            if !status.success() {
                                eprintln!("{}", i18n!(err_device_usbip_cancel, status = status));
                            }
                            break;
                        }
                        Ok(None) if Instant::now() < deadline => {
                            std::thread::sleep(Duration::from_millis(10))
                        }
                        _ => {
                            let _ = child.kill();
                            let _ = child.wait();
                            eprintln!("{}", i18n!(err_device_usbip_cancel_timeout));
                            break;
                        }
                    }
                }
            }
            Err(error) => eprintln!("{}", i18n!(err_device_usbip_cleanup, error = error)),
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn interface_instance_keeps_bluetooth_service_guid_and_usb_identity() {
        for (source, suffix) in [
            (
                "HID#VID_054C&PID_0DF2&MI_03#7&1234&0&0000",
                "#{4d1e55b2-f16f-11cf-88cb-001111000030}",
            ),
            (
                "HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0002054c_PID&0df2#8&1234&1&0000",
                "#{4d1e55b2-f16f-11cf-88cb-001111000030}",
            ),
            (
                "USB#VID_045e&PID_028e#7&1234&0&2",
                "#{ec87f1e3-c13b-4100-b5f7-8b84d54260cb}",
            ),
        ] {
            let path = format!(r"\\?\{source}{suffix}");
            assert_eq!(
                super::interface_instance(&path).unwrap(),
                source.replace('#', "\\").to_ascii_uppercase()
            );
        }
        assert!(super::interface_instance(r"\\?\HID").is_err());
        assert!(super::interface_instance(r"HID#VID_054C&PID_0DF2#{guid}").is_err());
    }

    #[test]
    fn usbip_server_allocates_its_port_and_reports_occupied_addresses() {
        use std::net::{TcpListener, TcpStream};

        let library_path = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("libVIIPER_raw.dll");
        let mut server = super::UsbIpServer::load(&library_path).unwrap();
        // 只验证 TCP 绑定和释放，不创建 USB 总线或设备。
        server.bind(0).unwrap();
        let port = server.port;
        let connected = TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).is_ok();
        drop(server);
        assert_ne!(port, 0);
        assert!(connected);
        assert!(TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).is_ok());

        let occupied = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        let mut server = super::UsbIpServer::load(&library_path).unwrap();
        assert!(server.bind(occupied.local_addr().unwrap().port()).is_err());
        assert_eq!(server.handle, 0);
    }
}
