//! DualSense 连接总控：汇总 USB 与蓝牙，协调实体隔离和虚拟输出生命周期。

#[cfg(windows)]
mod bluetooth;
#[cfg(windows)]
mod native;
#[cfg(windows)]
mod physical;
mod usb;

#[cfg(windows)]
use super::InputReport;
#[cfg(windows)]
use crate::devices::gamepad::{
    BackendDefinition, DeviceDefinition, DeviceInstance, Transport, hiding,
};
pub(crate) use usb::DualSenseUsb;

#[cfg(windows)]
pub(crate) fn discover() -> std::io::Result<Vec<DeviceInstance>> {
    let mut devices = usb::discover()?;
    devices.extend(bluetooth::discover()?);
    Ok(devices)
}

/// 同型号USB或蓝牙实体到虚拟USB手柄的输入转发，先释放虚拟设备再归还实体。
#[cfg(windows)]
pub struct Passthrough {
    native: native::NativeDevice,
    physical: Box<physical::Physical>,
    hiding: hiding::HidingLease,
}

#[cfg(windows)]
impl Passthrough {
    /// 打开唯一的 USB 或蓝牙 Edge；端口0由系统分配。
    pub fn open(library_path: impl AsRef<std::path::Path>, port: u16) -> std::io::Result<Self> {
        Self::open_selected(
            library_path.as_ref(),
            port,
            &super::super::dualsense_edge::DEFINITION,
            None,
        )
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
        crate::devices::gamepad::UsbIpServer::validate_port(port)?;
        let BackendDefinition::DualSense(usb) = &model.backend else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                i18n!(err_device_dualsense_backend),
            ));
        };
        let metadata = physical::Physical::discover(model, path)?;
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
                bluetooth::initialize(&physical.control)?;
            }
            let endpoint = match metadata.transport {
                Transport::Usb => (usb.usb_speed, usb.usb_interval),
                Transport::Bluetooth => bluetooth::VIRTUAL_ENDPOINT,
            };
            // Box 稳定地址，初始化失败也先释放 native，再释放实体控制句柄。
            let native = unsafe {
                native::NativeDevice::open(library_path, port, model.name, usb, &physical, endpoint)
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
    pub fn forward(&mut self) -> std::io::Result<Option<InputReport>> {
        let report = self.read()?;
        if let Some(report) = report.as_ref() {
            self.submit(report)?;
        }
        Ok(report)
    }

    pub(crate) fn read(&mut self) -> std::io::Result<Option<InputReport>> {
        self.physical.read()
    }

    pub(crate) fn read_with_wake(
        &mut self,
        wake: windows_sys::Win32::Foundation::HANDLE,
    ) -> std::io::Result<Option<InputReport>> {
        self.physical.read_with_wake(wake)
    }

    pub(crate) fn submit(&mut self, report: &InputReport) -> std::io::Result<()> {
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
