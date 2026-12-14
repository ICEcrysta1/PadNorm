//! 虚拟端点与宿主的错误转换和退出清理。

use std::io;
use std::path::Path;

use padnorm_gamepad::models::OutputKind;
use padnorm_message::message;
use padnorm_viiper::Endpoint;

use crate::integrations::output::Output;
use crate::mapping::gamepad::DeviceError;

pub(in crate::mapping::gamepad) fn open(
    library: &Path,
    kind: OutputKind,
    output: &Output,
) -> io::Result<Endpoint> {
    let output = output.clone();
    padnorm_platform::attach_usbip(kind, || {
        let cleanup = move |port, bus| cancel_reconnect(&output, port, bus);
        // 只加载应用随构建部署的 VIIPER 运行库。
        unsafe { Endpoint::open(library, kind, cleanup) }.map_err(device_error)
    })
}

pub(in crate::mapping::gamepad) fn device_error(error: io::Error) -> io::Error {
    match error.downcast::<padnorm_viiper::Error>() {
        Ok(error) => io::Error::other(DeviceError::Viiper(error)),
        Err(error) => error,
    }
}

fn cancel_reconnect(output: &Output, port: u16, bus: u32) {
    match padnorm_platform::cancel_reconnect(port, bus) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::TimedOut => {
            output.diagnostic(message::err_device_usbip_cancel_timeout())
        }
        Err(error) => output.diagnostic(message::err_device_usbip_cleanup(
            &crate::integrations::errors::to_text(&error),
        )),
    }
}
