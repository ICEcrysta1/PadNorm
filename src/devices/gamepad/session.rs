//! 设备接管会话，协调独立输入、原生输出、实体反馈和隔离租约。

use std::{ffi::c_void, ptr, sync::Mutex};

use super::{BackendDefinition, DeviceDefinition, Transport, hiding};
use crate::mapping::{
    GamepadButton, GamepadOutput, Input,
    gamepad::{
        inputs::{
            dualsense::{self, Physical as DualSensePhysical, PhysicalControl},
            xbox::{self, Physical as XboxPhysical},
        },
        outputs::{
            dualsense::{NativeDevice as DualSenseOutput, RawCallbacks},
            viiper::UsbIpServer,
            xbox::NativeDevice as XboxOutput,
        },
        reports::{
            dualsense::InputReport as DualSenseInputReport, xbox::InputReport as XboxInputReport,
        },
    },
};

pub(crate) enum DeviceBackend {
    DualSense {
        device: DualSensePassthrough,
        controls: &'static [GamepadButton],
        last: Option<DualSenseInputReport>,
    },
    Xbox {
        device: XboxPassthrough,
        last: Option<XboxInputReport>,
    },
}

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
                let device = DualSensePassthrough::open_path(&library, 0, model, path)?;
                Ok(Self::DualSense {
                    device,
                    controls: model.buttons,
                    last: None,
                })
            }
            BackendDefinition::Xbox360 => {
                let device = XboxPassthrough::open_path(&library, 0, model, path)?;
                Ok(Self::Xbox { device, last: None })
            }
        }
    }

    pub(crate) fn read(
        &mut self,
        wake: windows_sys::Win32::Foundation::HANDLE,
    ) -> std::io::Result<Option<Input>> {
        match self {
            Self::DualSense {
                device,
                controls,
                last,
            } => Ok(device.read_with_wake(wake)?.map(|report| {
                *last = Some(report);
                report.decode(controls)
            })),
            Self::Xbox { device, last } => Ok(device.read()?.map(|report| {
                *last = Some(report);
                report.decode()
            })),
        }
    }

    pub(crate) fn submit(&mut self, output: &GamepadOutput) -> std::io::Result<()> {
        match self {
            Self::DualSense {
                device,
                controls,
                last,
            } => device.submit(
                &last
                    .as_ref()
                    .expect("提交前已收到实体报告")
                    .encode(controls, output),
            ),
            Self::Xbox { device, last } => {
                device.submit(&last.as_ref().expect("提交前已收到实体报告").encode(output))
            }
        }
    }

    pub(crate) fn close(self) -> std::io::Result<()> {
        match self {
            Self::DualSense { device, .. } => device.close(),
            Self::Xbox { device, .. } => device.close(),
        }
    }
}

/// 同型号USB或蓝牙实体到虚拟USB手柄的输入转发，先释放虚拟设备再归还实体。
pub struct DualSensePassthrough {
    native: DualSenseOutput,
    physical: Box<DualSensePhysical>,
    hiding: hiding::HidingLease,
}

impl DualSensePassthrough {
    /// 打开唯一的 USB 或蓝牙 Edge；端口0由系统分配。
    pub fn open(library_path: impl AsRef<std::path::Path>, port: u16) -> std::io::Result<Self> {
        Self::open_selected(library_path.as_ref(), port, &super::DUALSENSE_EDGE, None)
    }

    /// 接管界面选中的实体 HID 实例，避免多只同型号手柄时选错设备。
    pub(crate) fn open_path(
        library_path: impl AsRef<std::path::Path>,
        port: u16,
        model: &'static DeviceDefinition,
        path: &str,
    ) -> std::io::Result<Self> {
        Self::open_selected(library_path.as_ref(), port, model, Some(path))
    }

    fn open_selected(
        library_path: &std::path::Path,
        port: u16,
        model: &'static DeviceDefinition,
        path: Option<&str>,
    ) -> std::io::Result<Self> {
        UsbIpServer::validate_port(port)?;
        let BackendDefinition::DualSense(usb) = &model.backend else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                i18n!(err_device_dualsense_backend),
            ));
        };
        let metadata = DualSensePhysical::discover(model, path)?;
        let (mut hiding, ()) = hiding::activate(&metadata.instance_id, |instance| {
            match metadata.transport {
                Transport::Usb => hiding::reconnect_device(instance),
                // 蓝牙直接隔离所选HID实例，不重连USB端口或重启蓝牙适配器。
                Transport::Bluetooth => Ok(()),
            }
        })?;
        let initialized = (|| {
            hiding.refresh()?;
            let mut physical = Box::new(metadata.acquire()?);
            if metadata.transport == Transport::Bluetooth {
                dualsense::initialize_bluetooth(&physical.control)?;
            }
            let endpoint = match metadata.transport {
                Transport::Usb => (usb.usb_speed, usb.usb_interval),
                Transport::Bluetooth => dualsense::VIRTUAL_ENDPOINT,
            };
            // Box 稳定地址，初始化失败也先释放 native，再释放实体控制句柄。
            let callbacks = RawCallbacks {
                user: ptr::from_ref(&physical.control).cast_mut().cast(),
                output,
                get_feature,
                set_feature,
            };
            let native = unsafe {
                DualSenseOutput::open(
                    library_path,
                    port,
                    model.name,
                    usb,
                    &physical.descriptor,
                    callbacks,
                    endpoint,
                )
            }?;
            physical.start_input()?;
            Ok((native, physical))
        })();
        match initialized {
            Ok((native, physical)) => Ok(Self {
                native,
                physical,
                hiding,
            }),
            Err(error) => {
                if let Err(release_error) = hiding.release() {
                    return Err(std::io::Error::other(i18n!(
                        err_device_restore_after_error,
                        error = error,
                        release_error = release_error
                    )));
                }
                Err(error)
            }
        }
    }

    /// 等待原始报告后原样提交，不增加转发定时器或限频。
    /// 暂无输入时最多等待250ms，返回None，便于调用方处理退出信号。
    pub fn forward(&mut self) -> std::io::Result<Option<DualSenseInputReport>> {
        let report = self.read()?;
        if let Some(report) = report.as_ref() {
            self.submit(report)?;
        }
        Ok(report)
    }

    pub(crate) fn read(&mut self) -> std::io::Result<Option<DualSenseInputReport>> {
        self.physical.read()
    }

    pub(crate) fn read_with_wake(
        &mut self,
        wake: windows_sys::Win32::Foundation::HANDLE,
    ) -> std::io::Result<Option<DualSenseInputReport>> {
        self.physical.read_with_wake(wake)
    }

    pub(crate) fn submit(&mut self, report: &DualSenseInputReport) -> std::io::Result<()> {
        self.native.submit(report)
    }

    /// 先停止虚拟设备、关闭实体，再恢复 HidHide。
    pub(crate) fn close(self) -> std::io::Result<()> {
        let Self {
            native,
            physical,
            mut hiding,
        } = self;
        drop(native);
        drop(physical);
        hiding.release()
    }
}

/// 实体与虚拟设备分别持有句柄，不通过全局 XInput 槽位读回自己的输出。
pub(crate) struct XboxPassthrough {
    native: XboxOutput,
    physical: std::sync::Arc<XboxPhysical>,
    hiding: hiding::HidingLease,
    next_poll: std::time::Instant,
}

impl XboxPassthrough {
    pub(crate) fn open_path(
        library_path: impl AsRef<std::path::Path>,
        port: u16,
        model: &'static DeviceDefinition,
        path: &str,
    ) -> std::io::Result<Self> {
        UsbIpServer::validate_port(port)?;
        let metadata = xbox::discover_physical(model)?
            .into_iter()
            .find(|device| device.path.eq_ignore_ascii_case(path))
            .ok_or_else(|| std::io::Error::other(i18n!(err_device_disconnected, model.name)))?;
        let (mut hiding, mut suspended) =
            hiding::activate(&metadata.instance_id, hiding::suspend_device)?;
        let initialized: std::io::Result<_> = (|| {
            // 实体暂时退出枚举后先创建虚拟输出，再恢复实体，避免实体占住首个 XInput 槽位。
            let native = XboxOutput::open(
                library_path.as_ref(),
                port,
                model.vendor_id,
                model.product_id,
            )?;
            suspended.resume()?;
            let physical = std::sync::Arc::new(metadata.acquire()?);
            hiding.refresh()?;
            let feedback = std::sync::Arc::downgrade(&physical);
            native.bind_rumble(move |left, right| {
                if let Some(physical) = feedback.upgrade() {
                    physical.rumble(left, right)?;
                }
                Ok(())
            })?;
            Ok((native, physical))
        })();
        drop(suspended);
        match initialized {
            Ok((native, physical)) => Ok(Self {
                native,
                physical,
                hiding,
                next_poll: std::time::Instant::now(),
            }),
            Err(error) => {
                if let Err(release_error) = hiding.release() {
                    return Err(std::io::Error::other(i18n!(
                        err_device_restore_after_error,
                        error = error,
                        release_error = release_error
                    )));
                }
                Err(error)
            }
        }
    }

    pub(crate) fn read(&mut self) -> std::io::Result<Option<XboxInputReport>> {
        // XUSB 提供当前状态而非逐份 USB 报告；持续轮询也用于推进保持键的连发。
        std::thread::sleep(
            self.next_poll
                .saturating_duration_since(std::time::Instant::now()),
        );
        let report = self.physical.read()?;
        self.next_poll = std::time::Instant::now() + std::time::Duration::from_millis(1);
        Ok(report)
    }

    pub(crate) fn submit(&mut self, report: &XboxInputReport) -> std::io::Result<()> {
        self.native.submit(report)
    }

    pub(crate) fn close(self) -> std::io::Result<()> {
        let Self {
            native,
            physical,
            mut hiding,
            ..
        } = self;
        drop(native);
        let stopped = physical.rumble(0, 0);
        drop(physical);
        let restored = hiding.release();
        match (stopped, restored) {
            (Ok(()), restored) => restored,
            (Err(error), Ok(())) => Err(error),
            (Err(error), Err(restore_error)) => Err(std::io::Error::other(i18n!(
                err_device_xbox_restore,
                error = error,
                restore_error = restore_error
            ))),
        }
    }
}

unsafe fn control<'a>(user: *mut c_void) -> &'a Mutex<PhysicalControl> {
    unsafe { &*user.cast::<Mutex<PhysicalControl>>() }
}

unsafe extern "C" fn output(user: *mut c_void, data: *const u8, length: u32) -> i32 {
    // Rust panic 不跨 C ABI；失败原样变成 USB 错误，绝不伪报成功。
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let bytes = unsafe { std::slice::from_raw_parts(data, length as usize) };
        let Ok(mut device) = (unsafe { control(user) }).lock() else {
            return -5;
        };
        match device.write(bytes) {
            Ok(n) if n == bytes.len() => 0,
            _ => -5,
        }
    }))
    .unwrap_or(-5)
}
unsafe extern "C" fn get_feature(user: *mut c_void, id: u8, data: *mut u8, capacity: u32) -> i32 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if capacity == 0 {
            return -32;
        }
        let bytes = unsafe { std::slice::from_raw_parts_mut(data, capacity as usize) };
        bytes[0] = id;
        let Ok(device) = (unsafe { control(user) }).lock() else {
            return -5;
        };
        match device.get_feature_report(bytes) {
            Ok(n) if n <= bytes.len() => n as i32,
            _ => -32,
        }
    }))
    .unwrap_or(-5)
}
unsafe extern "C" fn set_feature(user: *mut c_void, data: *const u8, length: u32) -> i32 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let bytes = unsafe { std::slice::from_raw_parts(data, length as usize) };
        let Ok(device) = (unsafe { control(user) }).lock() else {
            return -5;
        };
        match device.send_feature_report(bytes) {
            Ok(()) => 0,
            _ => -32,
        }
    }))
    .unwrap_or(-5)
}
