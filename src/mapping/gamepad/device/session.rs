//! 按顺序接管和释放设备，将实体报告交给解码器并提交原生输出。

use super::{
    Transport, hiding,
    models::{DUALSENSE_EDGE, DeviceDefinition, DeviceKind},
};
use crate::mapping::gamepad::{
    discovery::xbox,
    transport::{
        dualsense::{Physical as DualSensePhysical, PreparedDevice},
        xbox::Physical as XboxPhysical,
    },
};
use crate::mapping::{
    GamepadButton, GamepadOutput, Input,
    gamepad::{
        outputs::{
            self, dualsense::NativeDevice as DualSenseOutput, viiper::UsbIpServer,
            xbox::NativeDevice as XboxOutput,
        },
        reports::{
            dualsense::InputReport as DualSenseInputReport, xbox::InputReport as XboxInputReport,
        },
    },
};

pub(crate) enum Session {
    DualSense {
        device: DualSensePassthrough,
        input_buttons: &'static [GamepadButton],
        output_buttons: &'static [GamepadButton],
        last: Option<DualSenseInputReport>,
    },
    Xbox {
        device: XboxPassthrough,
        last: Option<XboxInputReport>,
    },
}

impl Session {
    pub(crate) fn open(model: &'static DeviceDefinition, path: &str) -> std::io::Result<Self> {
        let library = std::env::current_exe()?.with_file_name("libVIIPER_raw.dll");
        // 接管前确认应用配套运行库，不依赖启动目录，也不因缺失文件先重连手柄。
        let library = library.canonicalize().map_err(|error| {
            std::io::Error::new(
                error.kind(),
                i18n!(err_device_library, library.display(), error = error),
            )
        })?;
        match model.kind {
            DeviceKind::DualSense5 | DeviceKind::DualSenseEdge => {
                let device = DualSensePassthrough::open_selected(&library, 0, model, Some(path))?;
                Ok(Self::DualSense {
                    device,
                    input_buttons: model.input_buttons,
                    output_buttons: outputs::buttons(model.kind),
                    last: None,
                })
            }
            DeviceKind::Xbox360 => {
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
                input_buttons,
                last,
                ..
            } => Ok(device.physical.read_with_wake(wake)?.map(|report| {
                *last = Some(report);
                report.decode(input_buttons)
            })),
            Self::Xbox { device, last } => {
                Ok(device.physical.poll(&mut device.next_poll)?.map(|report| {
                    *last = Some(report);
                    report.decode()
                }))
            }
        }
    }

    pub(crate) fn submit(&mut self, output: &GamepadOutput) -> std::io::Result<()> {
        match self {
            Self::DualSense {
                device,
                output_buttons,
                last,
                ..
            } => device.native.submit(
                &last
                    .as_ref()
                    .expect("提交前已收到实体报告")
                    .encode(output_buttons, output),
            ),
            Self::Xbox { device, last } => device
                .native
                .submit(&last.as_ref().expect("提交前已收到实体报告").encode(output)),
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
        Self::open_selected(library_path.as_ref(), port, &DUALSENSE_EDGE, None)
    }

    fn open_selected(
        library_path: &std::path::Path,
        port: u16,
        model: &'static DeviceDefinition,
        path: Option<&str>,
    ) -> std::io::Result<Self> {
        UsbIpServer::validate_port(port)?;
        let metadata = PreparedDevice::select(model, path)?;
        let (mut hiding, ()) = hiding::activate(&metadata.instance_id, |instance| {
            match metadata.transport {
                Transport::Usb => hiding::reconnect_device(instance),
                // 蓝牙直接隔离所选HID实例，不重连USB端口或重启蓝牙适配器。
                Transport::Bluetooth => Ok(()),
            }
        })?;
        let initialized = (|| {
            hiding.refresh()?;
            let transport = metadata.transport;
            let (physical, descriptor) = metadata.open()?;
            let mut physical = Box::new(physical);
            // Box 稳定地址，初始化失败也先释放 native，再释放实体控制句柄。
            let native = unsafe {
                DualSenseOutput::open(
                    library_path,
                    port,
                    model,
                    transport,
                    &descriptor,
                    physical.raw_callbacks(),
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
        let report = self.physical.read()?;
        if let Some(report) = report.as_ref() {
            self.native.submit(report)?;
        }
        Ok(report)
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
        let metadata = xbox::select(model, path)?;
        let (mut hiding, mut suspended) =
            hiding::activate(&metadata.instance_id, hiding::suspend_device)?;
        let initialized: std::io::Result<_> = (|| {
            // 实体暂时退出枚举后先创建虚拟输出，再恢复实体，避免实体占住首个 XInput 槽位。
            let native = XboxOutput::open(library_path.as_ref(), port)?;
            suspended.resume()?;
            let physical = std::sync::Arc::new(XboxPhysical::open(&metadata.path, model)?);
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
