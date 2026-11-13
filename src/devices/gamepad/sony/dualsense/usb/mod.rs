//! 标准 DualSense 与 Edge 的 USB 发现、报告转发和隔离生命周期。

/// DualSense 原始 USB 后端参数；不要求其他协议提供无意义的 HID 参数。
#[derive(Debug)]
pub(crate) struct DualSenseUsb {
    pub interface: &'static str,
    pub raw_create_symbol: &'static [u8],
    pub usb_speed: u32,
    pub usb_interval: u8,
}

#[cfg(windows)]
use crate::devices::gamepad::{
    BackendDefinition, DEVICES, DeviceDefinition, DeviceInstance, hiding,
};
#[cfg(windows)]
mod native;
#[cfg(windows)]
mod physical;
#[cfg(windows)]
use super::InputReport;

/// 自动发现与接管复用同一身份条件，避免把本程序的虚拟接口识别成实体设备。
#[cfg(windows)]
fn matches_hid(model: &DeviceDefinition, device: &hidapi::DeviceInfo) -> bool {
    let BackendDefinition::DualSense(usb) = &model.backend else {
        return false;
    };
    device.vendor_id() == model.vendor_id
        && device.product_id() == model.product_id
        && device.usage_page() == 1
        && device.usage() == 5
        && device
            .path()
            .to_string_lossy()
            .to_ascii_lowercase()
            .contains(usb.interface)
}

#[cfg(windows)]
pub(crate) fn discover() -> std::io::Result<Vec<DeviceInstance>> {
    let api = hidapi::HidApi::new().map_err(std::io::Error::other)?;
    let mut devices = Vec::new();
    for info in api.device_list() {
        if let Some(model) = DEVICES
            .iter()
            .copied()
            .find(|model| matches_hid(model, info))
        {
            devices.push(DeviceInstance {
                id: info
                    .path()
                    .to_str()
                    .map_err(std::io::Error::other)?
                    .to_owned(),
                model,
            });
        }
    }
    Ok(devices)
}

/// 同型号实体到虚拟手柄的原始报告直通，先释放虚拟设备再归还实体。
#[cfg(windows)]
pub struct Passthrough {
    native: native::NativeDevice,
    physical: Box<physical::Physical>,
    hiding: hiding::HidingLease,
}

#[cfg(windows)]
impl Passthrough {
    /// 仅支持当前有线 USB Edge，DLL 路径指向项目构建的 raw 扩展；端口0由系统分配。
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
        let metadata = physical::Physical::discover(model, path)?;
        let (mut hiding, ()) = hiding::activate(&metadata.instance_id, hiding::reconnect_device)?;
        let initialized = (|| {
            hiding.refresh()?;
            let mut physical = Box::new(metadata.acquire()?);
            // Box 稳定地址，初始化失败也先释放 native，再释放实体控制句柄。
            let native =
                unsafe { native::NativeDevice::open(library_path, port, model, &physical) }?;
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
