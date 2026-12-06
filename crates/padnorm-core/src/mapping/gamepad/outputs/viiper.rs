//! VIIPER 原生端点的型号分派、错误和退出清理。

use std::io;
use std::path::Path;

use padnorm_message::message;
use padnorm_platform::virtual_usb;
use padnorm_platform::virtual_usb::OutputError;
use padnorm_viiper::Feedback;

use super::dualsense;
use super::xbox;
use crate::integrations::output::Output;
use crate::mapping::gamepad::DeviceError;
use crate::mapping::gamepad::GamepadOutput;
use crate::mapping::gamepad::device::models::DeviceKind;
use crate::mapping::gamepad::inputs::Sample;

pub(in crate::mapping::gamepad) enum Endpoint {
    DualSense5(dualsense::NativeDevice),
    DualSenseEdge(dualsense::NativeDevice),
    Xbox360(xbox::NativeDevice),
}

impl Endpoint {
    pub(in crate::mapping::gamepad) fn open(
        library: &Path,
        kind: DeviceKind,
        output: &Output,
    ) -> io::Result<Self> {
        virtual_usb::attach(kind == DeviceKind::Xbox360, || match kind {
            DeviceKind::DualSense5 => {
                dualsense::NativeDevice::open(library, kind, output).map(Self::DualSense5)
            }
            DeviceKind::DualSenseEdge => {
                dualsense::NativeDevice::open(library, kind, output).map(Self::DualSenseEdge)
            }
            DeviceKind::Xbox360 => xbox::NativeDevice::open(library, 0, output).map(Self::Xbox360),
        })
        .map_err(|error| {
            let kind = error.kind();
            match error.downcast::<OutputError>() {
                Ok(error) => io::Error::new(kind, DeviceError::Output(error)),
                Err(error) => error,
            }
        })
    }

    pub(in crate::mapping::gamepad) fn kind(&self) -> DeviceKind {
        match self {
            Self::DualSense5(_) => DeviceKind::DualSense5,
            Self::DualSenseEdge(_) => DeviceKind::DualSenseEdge,
            Self::Xbox360(_) => DeviceKind::Xbox360,
        }
    }

    pub(in crate::mapping::gamepad) fn submit(
        &self,
        mapped: &GamepadOutput,
        sample: &Sample,
    ) -> io::Result<()> {
        match self {
            Self::DualSense5(native) | Self::DualSenseEdge(native) => native.submit(
                dualsense::from_mapped(self.kind().output_buttons(), mapped, sample),
            ),
            Self::Xbox360(native) => native.submit(&xbox::OutputReport::from_mapped(mapped)),
        }
    }

    pub(in crate::mapping::gamepad) fn feedback(&self) -> Feedback {
        match self {
            Self::DualSense5(native) | Self::DualSenseEdge(native) => native.feedback(),
            Self::Xbox360(native) => native.feedback(),
        }
    }
}

pub(super) fn device_error(error: io::Error) -> io::Error {
    match error.downcast::<padnorm_viiper::Error>() {
        Ok(error) => io::Error::other(DeviceError::Viiper(error)),
        Err(error) => error,
    }
}

pub(super) fn cancel_reconnect(output: &Output, port: u16, bus: u32) {
    match virtual_usb::cancel_reconnect(port, bus) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::TimedOut => {
            output.diagnostic(message::err_device_usbip_cancel_timeout())
        }
        Err(error) => output.diagnostic(message::err_device_usbip_cleanup(
            &crate::integrations::errors::to_text(&error),
        )),
    }
}

#[cfg(test)]
#[path = "../../../../tests/src/mapping/gamepad/outputs/viiper_test.rs"]
mod tests;
