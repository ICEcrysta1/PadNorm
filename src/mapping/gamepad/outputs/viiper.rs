//! 本地化 VIIPER 错误并完成虚拟设备的退出清理。

use std::io;
use std::time::Duration;

use crate::i18n::message;
use crate::mapping::gamepad::DeviceError;

pub(super) fn localize(error: io::Error) -> io::Error {
    match error.downcast::<padnorm_viiper::Error>() {
        Ok(error) => io::Error::other(DeviceError::Viiper(error)),
        Err(error) => error,
    }
}

pub(super) fn cancel_reconnect(port: u16, bus: u32) {
    match padnorm_platform::virtual_usb::cancel_reconnect(port, bus) {
        Ok(Some(mut child)) => {
            match crate::wait::wait_for(Duration::from_secs(2), Duration::from_millis(10), || {
                child.try_wait()
            }) {
                Ok(Some(status)) if !status.success() => {
                    padnorm_platform::notification::diagnostic(message::err_device_usbip_cancel(
                        &status,
                    ));
                }
                Ok(Some(_)) => {}
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    padnorm_platform::notification::diagnostic(
                        message::err_device_usbip_cancel_timeout(),
                    );
                }
            }
        }
        Ok(None) => {}
        Err(error) => {
            padnorm_platform::notification::diagnostic(message::err_device_usbip_cleanup(&error))
        }
    }
}

#[cfg(test)]
#[path = "../../../../tests/src/mapping/gamepad/outputs/viiper_test.rs"]
mod tests;
