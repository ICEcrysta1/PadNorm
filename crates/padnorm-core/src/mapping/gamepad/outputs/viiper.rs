//! VIIPER 原生端点的型号分派、错误和退出清理。

use std::io;
use std::path::Path;

use padnorm_gamepad::inputs::Sample;
use padnorm_gamepad::models::OutputKind;
use padnorm_message::message;
use padnorm_viiper::Feedback;

use super::dualsense;
use super::xbox;
use crate::integrations::output::Output;
use crate::mapping::gamepad::DeviceError;
use crate::mapping::gamepad::GamepadOutput;

pub(in crate::mapping::gamepad) enum Endpoint {
    DualSense(dualsense::NativeDevice),
    DualSenseEdge(dualsense::NativeDevice),
    Xbox360(xbox::NativeDevice),
}

impl Endpoint {
    pub(in crate::mapping::gamepad) fn open(
        library: &Path,
        kind: OutputKind,
        output: &Output,
    ) -> io::Result<Self> {
        match kind {
            OutputKind::DualSense => {
                dualsense::NativeDevice::open(library, kind, output).map(Self::DualSense)
            }
            OutputKind::DualSenseEdge => {
                dualsense::NativeDevice::open(library, kind, output).map(Self::DualSenseEdge)
            }
            OutputKind::Xbox360 => xbox::NativeDevice::open(library, 0, output).map(Self::Xbox360),
        }
    }

    pub(in crate::mapping::gamepad) fn kind(&self) -> OutputKind {
        match self {
            Self::DualSense(_) => OutputKind::DualSense,
            Self::DualSenseEdge(_) => OutputKind::DualSenseEdge,
            Self::Xbox360(_) => OutputKind::Xbox360,
        }
    }

    pub(in crate::mapping::gamepad) fn submit(
        &self,
        mapped: &GamepadOutput,
        sample: &Sample,
    ) -> io::Result<()> {
        match self {
            Self::DualSense(native) | Self::DualSenseEdge(native) => native.submit(
                dualsense::from_mapped(self.kind().output_buttons(), mapped, sample),
            ),
            Self::Xbox360(native) => native.submit(&xbox::OutputReport::from_mapped(mapped)),
        }
    }

    pub(in crate::mapping::gamepad) fn feedback(&self) -> Feedback {
        match self {
            Self::DualSense(native) | Self::DualSenseEdge(native) => native.feedback(),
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

#[cfg(test)]
#[path = "../../../../tests/src/mapping/gamepad/outputs/viiper_test.rs"]
mod tests;
