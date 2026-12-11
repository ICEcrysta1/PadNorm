//! 实体输入、设备隔离与虚拟输出的共同会话。

use std::io;
use std::path::PathBuf;
use std::time::Duration;
use std::time::Instant;

use padnorm_message::message;
use padnorm_platform::discovery::uses_xinput_slot;
use padnorm_platform::hiding::OutputPreparation;
use padnorm_platform::hiding::Preparation;

use super::hiding;
use super::sdl::Sdl;
use crate::integrations::output::Output;
use crate::mapping::GamepadOutput;
use crate::mapping::gamepad::DeviceError;
use crate::mapping::gamepad::device::models::DeviceDefinition;
use crate::mapping::gamepad::device::models::DeviceKind;
use crate::mapping::gamepad::discovery::Connection;
use crate::mapping::gamepad::discovery::DeviceInfo;
use crate::mapping::gamepad::inputs::Sample;
use crate::mapping::gamepad::outputs::Endpoint;

pub(super) struct Session {
    pub(super) events: Output,
    endpoint: Option<Endpoint>,
    library: PathBuf,
    hiding: hiding::HidingLease,
    input_uses_xinput_slot: bool,
    motors: [u8; 2],
    color: Option<[u8; 3]>,
    next_rumble: Option<Instant>,
}

impl Session {
    pub(super) fn open(
        device: &DeviceInfo,
        model: &'static DeviceDefinition,
        output: DeviceKind,
        sdl: &mut Sdl,
        events: &Output,
        recovered: Option<hiding::HidingLease>,
    ) -> io::Result<(Self, Sample)> {
        let library = padnorm_viiper::bundled_library()?;
        let library = library
            .canonicalize()
            .map_err(|error| io::Error::new(error.kind(), DeviceError::Library(library, error)))?;
        let input_uses_xinput_slot = uses_xinput_slot(&device.id);
        let open_output = || Endpoint::open(&library, output, events);
        let (mut lease, early_output, reopen) = if let Some(lease) = recovered {
            let preparation = OutputPreparation::for_devices(
                input_uses_xinput_slot,
                output == DeviceKind::Xbox360,
            );
            let reopen = preparation.reopens_input();
            let early_output = if reopen {
                sdl.with_gamepads_closed(|| lease.attach_output(preparation, open_output))
                    .map(Some)
            } else {
                Ok(None)
            };
            (lease, early_output, reopen)
        } else {
            let preparation = Preparation::for_device(
                &device.id,
                input_uses_xinput_slot,
                output == DeviceKind::Xbox360,
                device.connection == Connection::Wireless,
            )
            .map_err(hiding::device_error)?;
            let reopen = preparation.reopens_input();
            let prepare = || hiding::activate(preparation, events, open_output);
            let (lease, early_output) = if reopen {
                sdl.with_gamepads_closed(prepare)?
            } else {
                prepare()?
            };
            (lease, Ok(early_output), reopen)
        };
        let opened = (|| {
            let early_output = early_output?;
            let sample = wait_for_input(sdl, &mut lease, &device.id, model, reopen)?;
            // 后端未提前挂接输出时，等待实体输入就绪。
            let endpoint = match early_output {
                Some(output) => output,
                None => open_output()?,
            };
            Ok((endpoint, sample))
        })();
        match opened {
            Ok((endpoint, sample)) => Ok((
                Self {
                    events: events.clone(),
                    endpoint: Some(endpoint),
                    library,
                    hiding: lease,
                    input_uses_xinput_slot,
                    motors: [0; 2],
                    color: None,
                    next_rumble: None,
                },
                sample,
            )),
            Err(error) => {
                // 回滚隔离后再枚举，避免沿用恢复前漏掉实体接口的 SDL 设备清单。
                let released = if reopen {
                    sdl.with_gamepads_closed(|| lease.release())
                } else {
                    lease.release()
                };
                crate::with_cleanup(Err(error), released, crate::Cleanup::Device)
            }
        }
    }

    pub(super) fn recover_input(
        preparation: Preparation,
        id: &str,
        sdl: &mut Sdl,
        events: &Output,
    ) -> io::Result<hiding::HidingLease> {
        let (mut lease, _) =
            sdl.with_gamepads_closed(|| hiding::activate(preparation, events, || Ok(())))?;
        let opened = open_input(sdl, &mut lease, id, true)
            .and_then(|sample| sample.ok_or_else(|| io::ErrorKind::TimedOut.into()));
        match opened {
            Ok(_) => Ok(lease),
            Err(error) => {
                let released = sdl.with_gamepads_closed(|| lease.release());
                crate::with_cleanup(Err(error), released, crate::Cleanup::Device)
            }
        }
    }

    pub(super) fn output_kind(&self) -> Option<DeviceKind> {
        self.endpoint.as_ref().map(Endpoint::kind)
    }

    /// 同时返回切换及回退过程中是否按平台要求重开过实体输入。
    pub(super) fn switch_output(
        &mut self,
        output: DeviceKind,
        id: &str,
        model: &DeviceDefinition,
        sdl: &mut Sdl,
    ) -> (io::Result<()>, bool) {
        let Some(previous) = self.output_kind() else {
            return (Err(io::ErrorKind::NotConnected.into()), false);
        };
        sdl.rumble(id, 0, 0);
        self.motors = [0; 2];
        self.color = None;
        self.next_rumble = None;
        if let Err(error) = self.retire_output() {
            self.events.diagnostic(message::err_device_neutral_frame(
                &crate::integrations::errors::to_text(&error),
            ));
        }

        let mut reopened = false;
        let mut open = |kind| {
            let preparation = OutputPreparation::for_devices(
                self.input_uses_xinput_slot,
                kind == DeviceKind::Xbox360,
            );
            let attach = || {
                self.hiding.attach_output(preparation, || {
                    Endpoint::open(&self.library, kind, &self.events)
                })
            };
            if preparation.reopens_input() {
                reopened = true;
                sdl.with_gamepads_closed(attach)
            } else {
                attach()
            }
        };
        let (endpoint, result) = match open(output) {
            Ok(endpoint) => (Some(endpoint), Ok(())),
            Err(error) => match open(previous) {
                Ok(endpoint) => (Some(endpoint), Err(error)),
                Err(restore) => (
                    None,
                    crate::with_cleanup(Err(error), Err(restore), crate::Cleanup::Device),
                ),
            },
        };
        if reopened && endpoint.is_some() {
            // 即使已恢复旧输出，也须先确认重新枚举的输入和隔离已恢复。
            let resumed = wait_for_input(sdl, &mut self.hiding, id, model, true);
            if let Err(error) = resumed {
                return (
                    crate::with_cleanup(result, Err(error), crate::Cleanup::Device),
                    reopened,
                );
            }
        }
        self.endpoint = endpoint;
        (result, reopened)
    }

    pub(super) fn submit(&self, output: &GamepadOutput, sample: &Sample) -> io::Result<()> {
        self.endpoint
            .as_ref()
            .ok_or(io::ErrorKind::NotConnected)?
            .submit(output, sample)
    }

    pub(super) fn feedback(&mut self, sdl: &Sdl, id: &str) {
        let Some(endpoint) = &self.endpoint else {
            return;
        };
        let desired = endpoint.feedback();
        let now = Instant::now();
        if desired.motors != self.motors || self.next_rumble.is_some_and(|next| now >= next) {
            let [left, right] = desired.motors;
            self.next_rumble = if sdl.rumble(id, left, right) {
                (desired.motors != [0; 2]).then_some(now + Duration::from_secs(2))
            } else {
                // SDL 在刚重连时可能尚未关联震动端点。
                Some(now + Duration::from_millis(100))
            };
            self.motors = desired.motors;
        }
        if let Some(color) = desired.color
            && Some(color) != self.color
        {
            sdl.set_led(id, color);
            self.color = Some(color);
        }
    }

    fn retire_output(&mut self) -> io::Result<()> {
        // 取走旧端点，中立帧提交失败也会立即释放。
        self.endpoint.take().map_or(Ok(()), |endpoint| {
            endpoint.submit(&GamepadOutput::default(), &Sample::default())
        })
    }

    pub(super) fn close(mut self, sdl: &Sdl, id: &str) -> io::Result<()> {
        let retired = self.retire_output();
        sdl.rumble(id, 0, 0);
        crate::with_cleanup(retired, self.hiding.release(), crate::Cleanup::Device)
    }
}

fn wait_for_input(
    sdl: &mut Sdl,
    lease: &mut hiding::HidingLease,
    id: &str,
    model: &DeviceDefinition,
    reopened: bool,
) -> io::Result<Sample> {
    open_input(sdl, lease, id, reopened)?.ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::TimedOut,
            DeviceError::Disconnected(model.name),
        )
    })
}

fn open_input(
    sdl: &mut Sdl,
    lease: &mut hiding::HidingLease,
    id: &str,
    reopened: bool,
) -> io::Result<Option<Sample>> {
    let sample = sdl.wait_for_sample(id, Duration::from_secs(10), reopened)?;
    if sample.is_some() {
        // 实体接口就绪后再刷新受隔离的子设备清单。
        lease.refresh()?;
    }
    Ok(sample)
}
