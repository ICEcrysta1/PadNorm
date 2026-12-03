//! 将 Xbox 360 输出接入 VIIPER 并等待系统完成枚举。

use std::io;
use std::path::Path;

use padnorm_platform::virtual_usb;
use padnorm_platform::virtual_usb::OutputError;
use padnorm_viiper::Feedback;
use padnorm_viiper::xbox::Xbox360;

use super::super::viiper;
use super::OutputReport;
use crate::integrations::output::Output;
use crate::mapping::gamepad::DeviceError;

pub(crate) struct NativeDevice(Xbox360);

impl NativeDevice {
    pub fn open(path: &Path, port: u16, output: &Output) -> io::Result<Self> {
        virtual_usb::attach_xbox(|| {
            // 应用和测试传入随构建部署的 VIIPER 运行库。
            let output = output.clone();
            let cancel_reconnect = move |port, bus| viiper::cancel_reconnect(&output, port, bus);
            unsafe { Xbox360::open(path, port, cancel_reconnect) }.map_err(viiper::device_error)
        })
        .map_err(|error| {
            let kind = error.kind();
            match error.downcast::<OutputError>() {
                Ok(error) => io::Error::new(kind, DeviceError::Output(error)),
                Err(error) => error,
            }
        })
        .map(Self)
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
            .map_err(viiper::device_error)
    }
}
