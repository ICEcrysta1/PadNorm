//! 将 Xbox 360 输出接入 VIIPER 并等待系统完成枚举。

use std::io;
use std::path::Path;
use std::time::Duration;

use padnorm_platform::virtual_usb::XboxSlot;
use padnorm_viiper::Feedback;
use padnorm_viiper::xbox::Xbox360;

use super::super::viiper;
use super::OutputReport;
use crate::mapping::gamepad::DeviceError;

pub(crate) struct NativeDevice(Xbox360);

impl NativeDevice {
    pub fn open(path: &Path, port: u16) -> io::Result<Self> {
        let slot =
            XboxSlot::available()?.ok_or_else(|| io::Error::other(DeviceError::XInputSlots))?;
        // 应用和测试传入随构建部署的 VIIPER 运行库。
        let device = unsafe { Xbox360::open(path, port, viiper::cancel_reconnect) }
            .map_err(viiper::localize)?;
        // 挂接后等虚拟输出占用槽位，再允许会话恢复实体。
        crate::wait::wait_for(Duration::from_secs(10), Duration::from_millis(20), || {
            Ok(slot.ready().then_some(()))
        })?
        .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, DeviceError::XInputReady))?;
        Ok(Self(device))
    }

    pub fn feedback(&self) -> Feedback {
        self.0.feedback()
    }

    pub fn submit(&self, input: &OutputReport) -> io::Result<()> {
        self.0
            .submit(
                input.buttons,
                [input.left_trigger, input.right_trigger],
                [input.left_stick, input.right_stick],
            )
            .map_err(viiper::localize)
    }
}
