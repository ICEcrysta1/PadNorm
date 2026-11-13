//! DualSense 家族总控：统一报告与连接入口，具体传输由子模块负责。

pub mod buttons;
pub mod left_stick;
mod report;
pub mod right_stick;
pub mod touchpad;
mod usb;

#[cfg(windows)]
pub use crate::devices::gamepad::hiding::run_guardian_if_requested;
pub use report::InputReport;
pub(crate) use usb::DualSenseUsb;
#[cfg(windows)]
pub(crate) use usb::discover;

/// 按连接方式持有设备，对外保持统一生命周期。
#[cfg(windows)]
pub struct Passthrough(Connection);

#[cfg(windows)]
enum Connection {
    Usb(usb::Passthrough),
}

#[cfg(windows)]
impl Passthrough {
    /// 打开有线 Edge；端口0由系统分配。
    pub fn open(library_path: impl AsRef<std::path::Path>, port: u16) -> std::io::Result<Self> {
        usb::Passthrough::open(library_path, port).map(|device| Self(Connection::Usb(device)))
    }

    pub(crate) fn open_path(
        library_path: impl AsRef<std::path::Path>,
        port: u16,
        model: &'static crate::devices::gamepad::DeviceDefinition,
        path: &str,
    ) -> std::io::Result<Self> {
        usb::Passthrough::open_path(library_path, port, model, path)
            .map(|device| Self(Connection::Usb(device)))
    }

    pub fn forward(&mut self) -> std::io::Result<Option<InputReport>> {
        match &mut self.0 {
            Connection::Usb(device) => device.forward(),
        }
    }

    pub(crate) fn read_with_wake(
        &mut self,
        wake: windows_sys::Win32::Foundation::HANDLE,
    ) -> std::io::Result<Option<InputReport>> {
        match &mut self.0 {
            Connection::Usb(device) => device.read_with_wake(wake),
        }
    }

    pub(crate) fn submit(&mut self, report: &InputReport) -> std::io::Result<()> {
        match &mut self.0 {
            Connection::Usb(device) => device.submit(report),
        }
    }

    pub(crate) fn close(self) -> std::io::Result<()> {
        match self.0 {
            Connection::Usb(device) => device.close(),
        }
    }
}
