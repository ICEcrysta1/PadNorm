//! 实体输入、设备隔离与虚拟输出的共同会话。

use std::io;
use std::path::PathBuf;

use padnorm_gamepad::discovery::DeviceInfo;
use padnorm_gamepad::inputs::Sample;
use padnorm_gamepad::models::InputCapabilities;
use padnorm_gamepad::models::OutputKind;
use padnorm_message::message;
use padnorm_platform::gamepad::Attached;
use padnorm_platform::gamepad::Gamepads;
use padnorm_viiper::Endpoint;

use super::hiding;
use crate::integrations::output::Output;
use crate::mapping::GamepadOutput;
use crate::mapping::gamepad::DeviceError;
use crate::mapping::gamepad::outputs;

pub(super) struct Session {
    pub(super) events: Output,
    endpoint: Option<Endpoint>,
    library: PathBuf,
}

impl Session {
    pub(super) fn open(
        expected: &DeviceInfo,
        pads: &mut Gamepads,
        events: &Output,
        kind: OutputKind,
    ) -> io::Result<(Self, DeviceInfo, Sample)> {
        let library = padnorm_viiper::bundled_library()?;
        let library = library
            .canonicalize()
            .map_err(|error| io::Error::new(error.kind(), DeviceError::Library(library, error)))?;
        let Attached {
            device,
            sample,
            output: endpoint,
        } = pads
            .takeover(expected, hiding::hooks(events), kind, || {
                outputs::open(&library, kind, events)
            })
            .map_err(hiding::device_error)?;
        Ok((
            Self {
                events: events.clone(),
                endpoint: Some(endpoint),
                library,
            },
            device,
            sample,
        ))
    }

    pub(super) fn output_kind(&self) -> Option<OutputKind> {
        self.endpoint.as_ref().map(Endpoint::kind)
    }

    pub(super) fn switch_output(
        &mut self,
        output: OutputKind,
        pads: &mut Gamepads,
    ) -> io::Result<(Sample, InputCapabilities, Option<io::Error>)> {
        let previous = self.output_kind().ok_or(io::ErrorKind::NotConnected)?;
        pads.stop_feedback();
        if let Err(error) = self.retire_output() {
            self.events.diagnostic(message::err_device_neutral_frame(
                &crate::integrations::errors::to_text(&error),
            ));
        }

        let mut open = |kind| {
            pads.attach_output(kind, || outputs::open(&self.library, kind, &self.events))
                .map_err(hiding::device_error)
        };
        let (attached, failed) = match open(output) {
            Ok(ready) => (ready, None),
            Err(error) => match open(previous) {
                Ok(ready) => (ready, Some(error)),
                Err(restore) => {
                    return crate::with_cleanup(Err(error), Err(restore), crate::Cleanup::Device);
                }
            },
        };
        self.endpoint = Some(attached.output);
        Ok((attached.sample, attached.device.capabilities, failed))
    }

    pub(super) fn submit(&self, output: &GamepadOutput, sample: &Sample) -> io::Result<()> {
        self.endpoint
            .as_ref()
            .ok_or(io::ErrorKind::NotConnected)?
            .submit(output, sample)
            .map_err(outputs::device_error)
    }

    pub(super) fn feedback(&self, pads: &mut Gamepads) {
        if let Some(endpoint) = &self.endpoint {
            let desired = endpoint.feedback();
            pads.feedback(desired.motors, desired.color);
        }
    }

    fn retire_output(&mut self) -> io::Result<()> {
        // 取走旧端点，中立帧提交失败也会立即释放。
        self.endpoint.take().map_or(Ok(()), |endpoint| {
            endpoint
                .submit(&GamepadOutput::default(), &Sample::default())
                .map_err(outputs::device_error)
        })
    }

    pub(super) fn close(mut self, pads: &mut Gamepads) -> io::Result<()> {
        let retired = self.retire_output();
        crate::with_cleanup(
            retired,
            pads.release().map_err(hiding::device_error),
            crate::Cleanup::Device,
        )
    }
}
