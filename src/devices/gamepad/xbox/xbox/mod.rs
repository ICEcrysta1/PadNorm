//! Xbox 家族总控：统一输入状态与连接入口，具体传输由子模块负责。

#[cfg(windows)]
mod usb;
#[cfg(windows)]
pub(crate) use usb::discover;

/// 保留 Xbox 原生的有符号 16 位摇杆及两路独立 8 位扳机。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct InputReport {
    pub(crate) buttons: u16,
    pub(crate) left_trigger: u8,
    pub(crate) right_trigger: u8,
    pub(crate) left_stick: [i16; 2],
    pub(crate) right_stick: [i16; 2],
}

/// 按连接方式持有设备，对外保持统一生命周期。
#[cfg(windows)]
pub(crate) struct Passthrough(Connection);

#[cfg(windows)]
enum Connection {
    Usb(usb::Passthrough),
}

#[cfg(windows)]
impl Passthrough {
    pub(crate) fn open_path(
        library_path: impl AsRef<std::path::Path>,
        port: u16,
        model: &'static crate::devices::gamepad::DeviceDefinition,
        path: &str,
    ) -> std::io::Result<Self> {
        usb::Passthrough::open_path(library_path, port, model, path)
            .map(|device| Self(Connection::Usb(device)))
    }

    pub(crate) fn read(&mut self) -> std::io::Result<Option<InputReport>> {
        match &mut self.0 {
            Connection::Usb(device) => device.read(),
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
